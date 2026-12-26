import Foundation
import Metal
import QuartzCore
import UIKit

@_silgen_name("voxlet_runtime_create")
private func c_voxlet_runtime_create(_ maxMemoryMb: UInt32, _ pixelUpscale: UInt32) -> OpaquePointer?

@_silgen_name("voxlet_runtime_destroy")
private func c_voxlet_runtime_destroy(_ handle: OpaquePointer?)

@_silgen_name("voxlet_runtime_load_vxc")
private func c_voxlet_runtime_load_vxc(
  _ handle: OpaquePointer?,
  _ bytesPtr: UnsafePointer<UInt8>?,
  _ bytesLen: Int
) -> Int32

@_silgen_name("voxlet_runtime_attach_metal_layer")
private func c_voxlet_runtime_attach_metal_layer(
  _ handle: OpaquePointer?,
  _ caMetalLayer: UnsafeMutableRawPointer?,
  _ width: UInt32,
  _ height: UInt32
) -> Int32

@_silgen_name("voxlet_runtime_resize")
private func c_voxlet_runtime_resize(_ handle: OpaquePointer?, _ width: UInt32, _ height: UInt32)

@_silgen_name("voxlet_runtime_send_packet")
private func c_voxlet_runtime_send_packet(
  _ handle: OpaquePointer?,
  _ packetCstr: UnsafePointer<CChar>?
) -> Int32

@_silgen_name("voxlet_runtime_step_and_render")
private func c_voxlet_runtime_step_and_render(_ handle: OpaquePointer?, _ dtMs: Float) -> Int32

@_silgen_name("voxlet_runtime_inspect_json")
private func c_voxlet_runtime_inspect_json(
  _ handle: OpaquePointer?,
  _ request: UnsafePointer<CChar>
) -> UnsafeMutablePointer<CChar>?

@_silgen_name("voxlet_runtime_poll_events")
private func c_voxlet_runtime_poll_events(
  _ handle: OpaquePointer?,
  _ outBuf: UnsafeMutablePointer<UInt8>?,
  _ outCap: Int
) -> Int32

@_silgen_name("voxlet_runtime_set_pixel_upscale")
private func c_voxlet_runtime_set_pixel_upscale(_ handle: OpaquePointer?, _ pixelUpscale: UInt32)

@_silgen_name("voxlet_compiler_exec")
private func c_voxlet_compiler_exec(_ requestCstr: UnsafePointer<CChar>?) -> UnsafeMutablePointer<CChar>?

@_silgen_name("voxlet_string_free")
private func c_voxlet_string_free(_ ptr: UnsafeMutablePointer<CChar>?)

/// A capability query may run before the first view is mounted.
public enum VoxletRuntime {
  public static func capabilitiesJson() -> String {
    inspect(nil, #"{"op":"capabilities"}"#)
  }

  fileprivate static func inspect(_ handle: OpaquePointer?, _ request: String) -> String {
    guard !request.utf8.contains(0),
          let ptr = request.withCString({ c_voxlet_runtime_inspect_json(handle, $0) }) else {
      return #"{"ok":false,"reason":"invalidResponse"}"#
    }
    defer { c_voxlet_string_free(ptr) }
    return String(cString: ptr)
  }
}

/// Thread-safe on-device pure-Rust compiler bridge (safe to invoke from background queues).
public enum VoxletCompiler {
  public static func exec(_ requestJson: String) -> String {
    let rawPtr = requestJson.withCString { cstr in
      c_voxlet_compiler_exec(cstr)
    }
    guard let ptr = rawPtr else {
      return "{\"ok\":false,\"error\":\"voxlet_compiler_exec returned null\"}"
    }
    defer { c_voxlet_string_free(ptr) }
    return String(cString: ptr)
  }
}

@MainActor
@objc public final class VoxletAppView: UIView {
  public override class var layerClass: AnyClass {
    CAMetalLayer.self
  }

  public var onEvent: ((String) -> Void)?
  public var onError: ((String) -> Void)?

  public var interactiveGestures: Bool = true {
    didSet {
      panGesture?.isEnabled = interactiveGestures
      pinchGesture?.isEnabled = interactiveGestures
    }
  }
  public var isPaused: Bool = false {
    didSet { syncDisplayLinkState() }
  }

  private var runtime: OpaquePointer?
  private var surfaceAttached = false
  private var bundleLoaded = false
  private var backgrounded = false
  private var displayLink: CADisplayLink?
  private var lastTimestamp: CFTimeInterval = 0
  private var lastBoundsSize: CGSize = .zero
  private let maxMemoryMB: UInt32
  private var pixelUpscale: UInt32
  private var panGesture: UIPanGestureRecognizer?
  private var pinchGesture: UIPinchGestureRecognizer?
  private var eventPollBuffer = [UInt8](repeating: 0, count: 16 * 1024)

  public init(
    frame: CGRect = .zero,
    maxMemoryMB: UInt32 = 96,
    pixelUpscale: UInt32 = 2
  ) {
    self.maxMemoryMB = maxMemoryMB
    self.pixelUpscale = max(1, pixelUpscale)
    super.init(frame: frame)
    setupView()
  }

  @objc public required init?(coder: NSCoder) {
    self.maxMemoryMB = 96
    self.pixelUpscale = 2
    super.init(coder: coder)
    setupView()
  }

  deinit {
    displayLink?.invalidate()
    if let rt = runtime {
      c_voxlet_runtime_destroy(rt)
    }
  }

  private func setupView() {
    isOpaque = true
    clipsToBounds = true
    contentScaleFactor = UIScreen.main.scale

    if let metalLayer = layer as? CAMetalLayer {
      metalLayer.pixelFormat = .bgra8Unorm
      metalLayer.framebufferOnly = true
      metalLayer.contentsScale = UIScreen.main.scale
    }

    runtime = c_voxlet_runtime_create(maxMemoryMB, pixelUpscale)

    let pan = UIPanGestureRecognizer(target: self, action: #selector(handlePan(_:)))
    pan.isEnabled = interactiveGestures
    addGestureRecognizer(pan)
    panGesture = pan

    let pinch = UIPinchGestureRecognizer(target: self, action: #selector(handlePinch(_:)))
    pinch.isEnabled = interactiveGestures
    addGestureRecognizer(pinch)
    pinchGesture = pinch

    NotificationCenter.default.addObserver(
      self,
      selector: #selector(appDidEnterBackground),
      name: UIApplication.didEnterBackgroundNotification,
      object: nil
    )
    NotificationCenter.default.addObserver(
      self,
      selector: #selector(appWillEnterForeground),
      name: UIApplication.willEnterForegroundNotification,
      object: nil
    )
  }

  public override func didMoveToWindow() {
    super.didMoveToWindow()
    if window == nil {
      // CADisplayLink retains its target even while paused.
      displayLink?.invalidate()
      displayLink = nil
    }
    syncDisplayLinkState()
  }

  public override func layoutSubviews() {
    super.layoutSubviews()
    guard let rt = runtime, bounds.width >= 4, bounds.height >= 4 else { return }
    let scale = window?.screen.scale ?? UIScreen.main.scale
    if let metalLayer = layer as? CAMetalLayer {
      metalLayer.contentsScale = scale
      let pw = UInt32(max(16, (bounds.width * scale).rounded()))
      let ph = UInt32(max(16, (bounds.height * scale).rounded()))
      metalLayer.drawableSize = CGSize(width: CGFloat(pw), height: CGFloat(ph))

      if !surfaceAttached {
        let rawLayer = Unmanaged.passUnretained(metalLayer).toOpaque()
        let code = c_voxlet_runtime_attach_metal_layer(rt, rawLayer, pw, ph)
        if code == 0 {
          surfaceAttached = true
        } else {
          onError?("Failed to attach CAMetalLayer to Voxlet wgpu runtime (code \(code))")
          return
        }
      } else if bounds.size != lastBoundsSize {
        c_voxlet_runtime_resize(rt, pw, ph)
      }
      lastBoundsSize = bounds.size
    }
    syncDisplayLinkState()
  }

  public func setPixelUpscale(_ upscale: UInt32) {
    let clamped = max(1, min(8, upscale))
    pixelUpscale = clamped
    if let rt = runtime {
      c_voxlet_runtime_set_pixel_upscale(rt, clamped)
    }
  }

  public func loadBundle(at url: URL) throws {
    bundleLoaded = false
    let data = try Data(contentsOf: url)
    try loadBundle(data: data)
  }

  public func loadBundle(data: Data) throws {
    bundleLoaded = false
    guard let rt = runtime else {
      throw NSError(domain: "VoxletKit", code: -1, userInfo: [NSLocalizedDescriptionKey: "Runtime unavailable"])
    }
    let rc: Int32 = data.withUnsafeBytes { rawBuf in
      guard let base = rawBuf.bindMemory(to: UInt8.self).baseAddress else { return -1 }
      return c_voxlet_runtime_load_vxc(rt, base, data.count)
    }
    if rc != 0 {
      let msg = "Failed to decode .vxc bundle (code \(rc))"
      onError?(msg)
      throw NSError(domain: "VoxletKit", code: Int(rc), userInfo: [NSLocalizedDescriptionKey: msg])
    }
    bundleLoaded = true
    syncDisplayLinkState()
  }

  /// Serialize reads and deterministic replay with display-link rendering and bundle replacement.
  public func inspectJson(_ request: String) -> String {
    guard let rt = runtime, bundleLoaded, surfaceAttached, window != nil, !backgrounded else {
      return #"{"ok":false,"reason":"noScene"}"#
    }
    return VoxletRuntime.inspect(rt, request)
  }

  @discardableResult
  public func sendPacket(_ json: String) -> Bool {
    guard let rt = runtime else { return false }
    let rc = json.withCString { cstr in
      c_voxlet_runtime_send_packet(rt, cstr)
    }
    if rc != 0 {
      onError?("Invalid Voxlet packet (code \(rc))")
      return false
    }
    return true
  }

  private func syncDisplayLinkState() {
    let shouldRun = window != nil && !isHidden && !isPaused && !backgrounded
    if shouldRun {
      if displayLink == nil {
        let link = CADisplayLink(target: self, selector: #selector(onDisplayTick(_:)))
        if #available(iOS 15.0, *) {
          link.preferredFrameRateRange = CAFrameRateRange(minimum: 30, maximum: 120, preferred: 60)
        }
        link.add(to: .main, forMode: .common)
        displayLink = link
        lastTimestamp = 0
      }
      displayLink?.isPaused = false
    } else {
      displayLink?.isPaused = true
      lastTimestamp = 0
    }
  }

  @objc private func appDidEnterBackground() {
    backgrounded = true
    displayLink?.isPaused = true
    lastTimestamp = 0
  }

  @objc private func appWillEnterForeground() {
    backgrounded = false
    syncDisplayLinkState()
  }

  @objc private func onDisplayTick(_ link: CADisplayLink) {
    guard surfaceAttached, let rt = runtime else { return }
    let dtMs: Float
    if lastTimestamp > 0 {
      dtMs = Float(min(0.05, max(0.001, link.timestamp - lastTimestamp)) * 1000.0)
    } else {
      dtMs = 16.667
    }
    lastTimestamp = link.timestamp

    let rc = c_voxlet_runtime_step_and_render(rt, dtMs)
    if rc != 0 {
      onError?("Voxlet frame render failed (code \(rc))")
      displayLink?.isPaused = true
      return
    }

    let written = eventPollBuffer.withUnsafeMutableBufferPointer { buf in
      c_voxlet_runtime_poll_events(rt, buf.baseAddress, buf.count)
    }
    if written > 0, let json = String(bytes: eventPollBuffer.prefix(Int(written)), encoding: .utf8) {
      onEvent?(json)
    }
  }

  private var lastPanPoint: CGPoint = .zero

  @objc private func handlePan(_ gr: UIPanGestureRecognizer) {
    guard interactiveGestures else { return }
    let pt = gr.translation(in: self)
    if gr.state == .began {
      lastPanPoint = .zero
    }
    let dx = Float(pt.x - lastPanPoint.x) * -0.22
    let dy = Float(pt.y - lastPanPoint.y) * 0.22
    lastPanPoint = pt
    if abs(dx) > 0.001 || abs(dy) > 0.001 {
      _ = sendPacket("{\"cmd\":\"panCamera\",\"dx\":\(dx),\"dy\":\(dy)}")
    }
  }

  @objc private func handlePinch(_ gr: UIPinchGestureRecognizer) {
    guard interactiveGestures else { return }
    if gr.state == .changed && gr.scale > 0.05 {
      let factor = Float(1.0 / gr.scale)
      gr.scale = 1.0
      _ = sendPacket("{\"cmd\":\"zoomCamera\",\"factor\":\(factor)}")
    }
  }
}
