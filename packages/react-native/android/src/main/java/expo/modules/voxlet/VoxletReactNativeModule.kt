package expo.modules.voxlet

import android.content.Context
import android.net.Uri
import android.view.MotionEvent
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import com.facebook.react.uimanager.events.NativeGestureUtil
import com.voxlet.VoxletNativeBridge
import com.voxlet.VoxletView
import expo.modules.kotlin.AppContext
import expo.modules.kotlin.modules.Module
import expo.modules.kotlin.modules.ModuleDefinition
import expo.modules.kotlin.viewevent.EventDispatcher
import expo.modules.kotlin.views.ExpoView
import java.io.File

class VoxletReactNativeModule : Module() {
  override fun definition() = ModuleDefinition {
    Name("VoxletReactNative")

    Constant("isNativeLibraryLoaded") {
      VoxletNativeBridge.isAvailable
    }

    Constant("runtimeCapabilitiesJson") {
      VoxletNativeBridge.capabilitiesJson()
    }

    AsyncFunction("compileExec") { requestJson: String ->
      if (!VoxletNativeBridge.isAvailable) {
        return@AsyncFunction """{"ok":false,"error":"Voxlet native library unavailable on this Android ABI"}"""
      }
      VoxletNativeBridge.nativeCompileExec(requestJson)
    }

    View(VoxletExpoView::class) {
      Events("onEvent", "onFailure")

      // Expo dispatches view functions on the UI thread, serialized with frame callbacks.
      AsyncFunction("inspectJson") { view: VoxletExpoView, uri: String, reloadKey: String, request: String ->
        view.inspectJson(uri, reloadKey, request)
      }

      Prop("bundleUri") { view: VoxletExpoView, uri: String ->
        view.setBundleUri(uri)
      }
      Prop("reloadKey") { view: VoxletExpoView, key: String ->
        view.setReloadKey(key)
      }
      Prop("pixelUpscale") { view: VoxletExpoView, upscale: Int ->
        view.setPixelUpscale(upscale)
      }
      Prop("packet") { view: VoxletExpoView, packet: String ->
        view.receivePacket(packet)
      }
      Prop("packets") { view: VoxletExpoView, packets: List<String> ->
        view.receivePackets(packets)
      }
      Prop("transparent") { view: VoxletExpoView, transparent: Boolean ->
        view.setTransparent(transparent)
      }
      Prop("paused") { view: VoxletExpoView, paused: Boolean ->
        view.setPaused(paused)
      }
      Prop("interactive") { view: VoxletExpoView, interactive: Boolean ->
        view.setInteractive(interactive)
      }
      OnViewDestroys { view: VoxletExpoView ->
        view.destroy()
      }
    }
  }
}

class VoxletExpoView(context: Context, appContext: AppContext) : ExpoView(context, appContext) {
  private val onEvent by EventDispatcher()
  private val onFailure by EventDispatcher()
  private var voxletView: VoxletView? = VoxletView(context, maxMemoryMb = 96, pixelUpscale = 2)
  private var loadedUri: String = ""
  private var loadedReloadKey: String = ""
  private var pendingUri: String = ""
  private var pendingReloadKey: String = ""
  private var handlingNativeDrag = false

  init {
    voxletView?.let { child ->
      child.onEventsJson = { data ->
        post { onEvent(mapOf("data" to data)) }
      }
      child.onError = { message ->
        post { onFailure(mapOf("message" to message)) }
      }
      // Mirror NshTranscriptView touch handoff so React Native cancels outer Pressable/ScrollView tracking
      child.onGestureCaptured = { ev ->
        if (!handlingNativeDrag) {
          handlingNativeDrag = true
          NativeGestureUtil.notifyNativeGestureStarted(this, ev)
        }
      }
      addView(child, LayoutParams(MATCH_PARENT, MATCH_PARENT))
    }
  }

  override fun dispatchTouchEvent(ev: MotionEvent): Boolean {
    val handled = super.dispatchTouchEvent(ev)
    if (handlingNativeDrag &&
      (ev.actionMasked == MotionEvent.ACTION_UP || ev.actionMasked == MotionEvent.ACTION_CANCEL)
    ) {
      handlingNativeDrag = false
      NativeGestureUtil.notifyNativeGestureEnded(this, ev)
    }
    return handled
  }

  fun setBundleUri(uri: String) {
    pendingUri = uri
    reloadIfNeeded()
  }

  fun setReloadKey(key: String) {
    pendingReloadKey = key
    reloadIfNeeded()
  }

  fun setPixelUpscale(upscale: Int) {
    voxletView?.setPixelUpscale(upscale)
  }

  fun inspectJson(uri: String, reloadKey: String, request: String): String {
    if (loadedUri.isEmpty() || uri != loadedUri || reloadKey != loadedReloadKey ||
      uri != pendingUri || reloadKey != pendingReloadKey) {
      return """{"ok":false,"reason":"staleSample"}"""
    }
    return voxletView?.inspectJson(request) ?: """{"ok":false,"reason":"noScene"}"""
  }

  private fun reloadIfNeeded() {
    val uri = pendingUri
    if (uri.isEmpty()) return
    if (uri == loadedUri && pendingReloadKey == loadedReloadKey) return
    loadedUri = ""
    val cleanUri = uri.substringBefore('?')
    try {
      val bytes = when {
        cleanUri.startsWith("file://") -> File(Uri.parse(cleanUri).path ?: "").readBytes()
        cleanUri.startsWith("/") -> File(cleanUri).readBytes()
        else -> context.assets.open(if (cleanUri.endsWith(".vxc")) cleanUri else "$cleanUri.vxc").use { it.readBytes() }
      }
      if (voxletView?.loadVxcBytes(bytes) == true) {
        loadedUri = uri
        loadedReloadKey = pendingReloadKey
      }
    } catch (e: Throwable) {
      post { onFailure(mapOf("message" to (e.message ?: "Failed to load .vxc bundle"))) }
    }
  }

  fun receivePacket(packet: String) {
    if (packet.isNotEmpty()) {
      voxletView?.sendPacket(packet)
    }
  }

  fun receivePackets(packets: List<String>) {
    for (packet in packets) {
      if (packet.isNotEmpty()) {
        voxletView?.sendPacket(packet)
      }
    }
  }

  fun setTransparent(transparent: Boolean) {
    voxletView?.isTransparent = transparent
  }

  fun setPaused(paused: Boolean) {
    voxletView?.isPaused = paused
  }

  fun setInteractive(interactive: Boolean) {
    voxletView?.interactiveGestures = interactive
  }

  fun destroy() {
    voxletView?.destroy()
    voxletView = null
  }
}
