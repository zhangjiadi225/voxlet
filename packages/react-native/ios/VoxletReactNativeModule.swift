import ExpoModulesCore
import UIKit
import VoxletKit

public final class VoxletReactNativeModule: Module {
  public func definition() -> ModuleDefinition {
    Name("VoxletReactNative")

    Constant("isNativeLibraryLoaded") {
      return true
    }

    Constant("runtimeCapabilitiesJson") {
      VoxletRuntime.capabilitiesJson()
    }

    AsyncFunction("compileExec") { (requestJson: String) -> String in
      return VoxletCompiler.exec(requestJson)
    }

    View(VoxletExpoView.self) {
      Events("onEvent", "onFailure")

      AsyncFunction("inspectJson") { (view: VoxletExpoView, uri: String, reloadKey: String, request: String) -> String in
        view.inspectJson(uri: uri, reloadKey: reloadKey, request: request)
      }.runOnQueue(.main)

      Prop("bundleUri") { (view: VoxletExpoView, uri: String) in
        view.setBundleUri(uri)
      }

      Prop("reloadKey") { (view: VoxletExpoView, key: String) in
        view.setReloadKey(key)
      }

      Prop("pixelUpscale") { (view: VoxletExpoView, upscale: Int) in
        view.setPixelUpscale(upscale)
      }

      Prop("packet") { (view: VoxletExpoView, packet: String) in
        view.receivePacket(packet)
      }

      Prop("packets") { (view: VoxletExpoView, packets: [String]) in
        view.receivePackets(packets)
      }

      Prop("transparent") { (view: VoxletExpoView, transparent: Bool) in
        view.setTransparent(transparent)
      }

      Prop("paused") { (view: VoxletExpoView, paused: Bool) in
        view.setPaused(paused)
      }

      Prop("interactive") { (view: VoxletExpoView, interactive: Bool) in
        view.setInteractive(interactive)
      }
    }
  }
}

final class VoxletExpoView: ExpoView {
  private let onEvent = EventDispatcher()
  private let onFailure = EventDispatcher()
  private var rendererView: VoxletAppView?
  private var loadedUri: String = ""
  private var loadedReloadKey: String = ""
  private var pendingUri: String = ""
  private var pendingReloadKey: String = ""
  private var isTransparentBg: Bool = false

  required init(appContext: AppContext? = nil) {
    super.init(appContext: appContext)
    let appView = VoxletAppView(frame: bounds, maxMemoryMB: 96, pixelUpscale: 2)
    appView.autoresizingMask = [.flexibleWidth, .flexibleHeight]
    appView.onEvent = { [weak self] json in
      self?.onEvent(["data": json])
    }
    appView.onError = { [weak self] message in
      DispatchQueue.main.async {
        self?.onFailure(["message": message])
      }
    }
    addSubview(appView)
    rendererView = appView
  }

  func setBundleUri(_ uri: String) {
    pendingUri = uri
    reloadIfNeeded()
  }

  func setReloadKey(_ key: String) {
    pendingReloadKey = key
    reloadIfNeeded()
  }

  func setPixelUpscale(_ upscale: Int) {
    rendererView?.setPixelUpscale(UInt32(max(1, min(8, upscale))))
  }

  func inspectJson(uri: String, reloadKey: String, request: String) -> String {
    guard let rendererView, !loadedUri.isEmpty, uri == loadedUri, reloadKey == loadedReloadKey,
          pendingUri == uri, pendingReloadKey == reloadKey else {
      return #"{"ok":false,"reason":"staleSample"}"#
    }
    return rendererView.inspectJson(request)
  }

  private func reloadIfNeeded() {
    let uri = pendingUri
    guard !uri.isEmpty, let rendererView else { return }
    if uri == loadedUri && pendingReloadKey == loadedReloadKey {
      return
    }
    loadedUri = ""
    let cleanUri = uri.split(separator: "?", maxSplits: 1, omittingEmptySubsequences: false).first.map(String.init) ?? uri
    let url: URL?
    if cleanUri.hasPrefix("file://") {
      if let parsed = URL(string: cleanUri) {
        url = parsed
      } else {
        let rawPath = String(cleanUri.dropFirst("file://".count))
        url = URL(fileURLWithPath: rawPath.removingPercentEncoding ?? rawPath)
      }
    } else if cleanUri.hasPrefix("/") {
      url = URL(fileURLWithPath: cleanUri)
    } else {
      url = Bundle.main.url(forResource: cleanUri, withExtension: "vxc")
    }
    guard let targetUrl = url else {
      DispatchQueue.main.async { [weak self] in
        self?.onFailure(["message": "Cannot resolve .vxc bundle URI: \(uri)"])
      }
      return
    }
    do {
      try rendererView.loadBundle(at: targetUrl)
      loadedUri = uri
      loadedReloadKey = pendingReloadKey
      if isTransparentBg {
        _ = rendererView.sendPacket(
          "{\"cmd\":\"setRenderStyle\",\"transparent_bg\":true,\"parallax_strength\":0,\"dof_strength\":0,\"sprite_lighting\":0}"
        )
      }
    } catch {
      DispatchQueue.main.async { [weak self] in
        self?.onFailure(["message": error.localizedDescription])
      }
    }
  }

  func receivePacket(_ packet: String) {
    guard !packet.isEmpty else { return }
    _ = rendererView?.sendPacket(packet)
  }

  func receivePackets(_ packets: [String]) {
    for packet in packets where !packet.isEmpty {
      _ = rendererView?.sendPacket(packet)
    }
  }

  func setTransparent(_ transparent: Bool) {
    isTransparentBg = transparent
    isOpaque = !transparent
    backgroundColor = transparent ? .clear : nil
    if let rendererView {
      rendererView.isOpaque = !transparent
      rendererView.backgroundColor = transparent ? .clear : nil
      if let metalLayer = rendererView.layer as? CAMetalLayer {
        metalLayer.isOpaque = !transparent
      }
      let flag = transparent ? "true" : "false"
      _ = rendererView.sendPacket(
        "{\"cmd\":\"setRenderStyle\",\"transparent_bg\":\(flag),\"parallax_strength\":0,\"dof_strength\":0,\"sprite_lighting\":0}"
      )
    }
  }

  func setPaused(_ paused: Bool) {
    rendererView?.isPaused = paused
  }

  func setInteractive(_ interactive: Bool) {
    rendererView?.interactiveGestures = interactive
  }
}
