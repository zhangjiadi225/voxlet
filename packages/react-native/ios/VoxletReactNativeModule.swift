import ExpoModulesCore
import UIKit
import VoxletKit

public final class VoxletReactNativeModule: Module {
  public func definition() -> ModuleDefinition {
    Name("VoxletReactNative")

    View(VoxletExpoView.self) {
      Events("onEvent", "onFailure")

      Prop("bundleUri") { (view: VoxletExpoView, uri: String) in
        view.loadBundleUri(uri)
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

  func loadBundleUri(_ uri: String) {
    guard !uri.isEmpty, uri != loadedUri, let rendererView else { return }
    loadedUri = uri
    let url: URL?
    if uri.hasPrefix("file://") {
      url = URL(string: uri)
    } else if uri.hasPrefix("/") {
      url = URL(fileURLWithPath: uri)
    } else {
      url = Bundle.main.url(forResource: uri, withExtension: "vxc")
    }
    guard let targetUrl = url else {
      DispatchQueue.main.async { [weak self] in
        self?.onFailure(["message": "Cannot resolve .vxc bundle URI: \(uri)"])
      }
      return
    }
    do {
      try rendererView.loadBundle(at: targetUrl)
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
