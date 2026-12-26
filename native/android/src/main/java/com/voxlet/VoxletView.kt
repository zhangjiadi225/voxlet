package com.voxlet

import android.content.Context
import android.graphics.SurfaceTexture
import android.os.Looper
import android.view.Choreographer
import android.view.GestureDetector
import android.view.MotionEvent
import android.view.ScaleGestureDetector
import android.view.Surface
import android.view.TextureView
import android.widget.FrameLayout

object VoxletNativeBridge {
  val isAvailable: Boolean = try {
    System.loadLibrary("voxlet_ffi")
    true
  } catch (_: UnsatisfiedLinkError) {
    false
  }

  external fun nativeCreate(maxMemoryMb: Int, pixelUpscale: Int): Long
  external fun nativeDestroy(handle: Long)
  external fun nativeLoadVxc(handle: Long, data: ByteArray): Int
  external fun nativeAttachSurface(handle: Long, surface: Surface, width: Int, height: Int): Int
  external fun nativeResize(handle: Long, width: Int, height: Int)
  external fun nativeSendPacket(handle: Long, packetJson: String): Int
  external fun nativeStepAndRender(handle: Long, dtMs: Float): Int
  external fun nativePollEvents(handle: Long): String?
  external fun nativeSetPixelUpscale(handle: Long, pixelUpscale: Int)
  external fun nativeCompileExec(requestJson: String): String
  private external fun nativeInspectJson(handle: Long, requestJson: String): String?

  fun capabilitiesJson(): String = inspect(0L, """{"op":"capabilities"}""")

  internal fun inspect(handle: Long, requestJson: String): String {
    val unsupported = """{"ok":false,"reason":"unsupported"}"""
    if (!isAvailable) return unsupported
    return try {
      nativeInspectJson(handle, requestJson) ?: """{"ok":false,"reason":"invalidResponse"}"""
    } catch (_: UnsatisfiedLinkError) {
      // A previously installed ABI may predate the inspection entry point.
      unsupported
    }
  }
}

class VoxletView(
  context: Context,
  maxMemoryMb: Int = 96,
  pixelUpscale: Int = 2,
) : FrameLayout(context), TextureView.SurfaceTextureListener, Choreographer.FrameCallback {

  var onError: ((String) -> Unit)? = null
  var onEventsJson: ((String) -> Unit)? = null
  var onGestureCaptured: ((MotionEvent) -> Unit)? = null
  var interactiveGestures: Boolean = true
  var isTransparent: Boolean = false
    set(value) {
      field = value
      textureView.isOpaque = !value
      if (handle != 0L) {
        sendPacket("""{"cmd":"setRenderStyle","transparent_bg":$value,"parallax_strength":0,"dof_strength":0,"sprite_lighting":0}""")
      }
    }
  var isPaused: Boolean = false
    set(value) {
      field = value
      syncFrameLoop()
    }

  private var handle: Long = if (VoxletNativeBridge.isAvailable) {
    VoxletNativeBridge.nativeCreate(maxMemoryMb, pixelUpscale)
  } else {
    0L
  }
  private val textureView = TextureView(context)
  private var activeSurface: Surface? = null
  private var surfaceReady = false
  private var bundleLoaded = false
  private var loopActive = false
  private var lastFrameNanos = 0L

  private val scaleDetector = ScaleGestureDetector(
    context,
    object : ScaleGestureDetector.SimpleOnScaleGestureListener() {
      override fun onScale(detector: ScaleGestureDetector): Boolean {
        if (!interactiveGestures || detector.scaleFactor <= 0.05f) return false
        val factor = 1.0f / detector.scaleFactor
        sendPacket("""{"cmd":"zoomCamera","factor":$factor}""")
        return true
      }
    }
  )

  private val panDetector = GestureDetector(
    context,
    object : GestureDetector.SimpleOnGestureListener() {
      override fun onDown(e: MotionEvent): Boolean = interactiveGestures
      override fun onScroll(
        e1: MotionEvent?,
        e2: MotionEvent,
        distanceX: Float,
        distanceY: Float,
      ): Boolean {
        if (!interactiveGestures) return false
        onGestureCaptured?.invoke(e2)
        parent?.requestDisallowInterceptTouchEvent(true)
        val dx = distanceX * 0.16f
        val dy = -distanceY * 0.16f
        sendPacket("""{"cmd":"panCamera","dx":$dx,"dy":$dy}""")
        return true
      }
    }
  )

  init {
    textureView.isOpaque = true
    textureView.surfaceTextureListener = this
    addView(textureView, LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.MATCH_PARENT))
  }

  fun setPixelUpscale(upscale: Int) {
    if (handle != 0L) {
      VoxletNativeBridge.nativeSetPixelUpscale(handle, upscale.coerceIn(1, 8))
    }
  }

  fun loadVxcBytes(bytes: ByteArray): Boolean {
    bundleLoaded = false
    if (!VoxletNativeBridge.isAvailable || handle == 0L) {
      onError?.invoke("Voxlet native library unavailable on this Android ABI")
      return false
    }
    val rc = VoxletNativeBridge.nativeLoadVxc(handle, bytes)
    if (rc != 0) {
      onError?.invoke("Failed to decode .vxc bundle (code $rc)")
      return false
    }
    if (isTransparent) {
      sendPacket("""{"cmd":"setRenderStyle","transparent_bg":true,"parallax_strength":0,"dof_strength":0,"sprite_lighting":0}""")
    }
    bundleLoaded = true
    pollPendingEvents()
    syncFrameLoop()
    return true
  }

  /** Run on the same UI thread that renders, reloads and destroys this handle. */
  fun inspectJson(requestJson: String): String {
    check(Looper.myLooper() === Looper.getMainLooper()) { "Inspect VoxletView on the main thread" }
    if (handle == 0L || !bundleLoaded || !surfaceReady || !isAttachedToWindow) {
      return """{"ok":false,"reason":"noScene"}"""
    }
    return VoxletNativeBridge.inspect(handle, requestJson)
  }

  private fun pollPendingEvents() {
    if (handle == 0L) return
    val json = VoxletNativeBridge.nativePollEvents(handle)
    if (!json.isNullOrEmpty()) {
      onEventsJson?.invoke(json)
    }
  }

  fun sendPacket(packetJson: String): Boolean {
    if (handle == 0L) return false
    val rc = VoxletNativeBridge.nativeSendPacket(handle, packetJson)
    if (rc != 0) {
      onError?.invoke("Invalid Voxlet packet (code $rc)")
      return false
    }
    return true
  }

  fun destroy() {
    check(Looper.myLooper() === Looper.getMainLooper()) { "Destroy VoxletView on the main thread" }
    stopFrameLoop()
    bundleLoaded = false
    onEventsJson = null
    onError = null
    onGestureCaptured = null
    activeSurface?.release()
    activeSurface = null
    surfaceReady = false
    if (handle != 0L) {
      VoxletNativeBridge.nativeDestroy(handle)
      handle = 0L
    }
  }

  override fun onTouchEvent(event: MotionEvent): Boolean {
    if (!interactiveGestures) return super.onTouchEvent(event)
    val scaled = scaleDetector.onTouchEvent(event)
    val panned = panDetector.onTouchEvent(event)
    return scaled || panned || super.onTouchEvent(event)
  }

  override fun onSurfaceTextureAvailable(st: SurfaceTexture, width: Int, height: Int) {
    if (handle == 0L) return
    val surface = Surface(st)
    activeSurface = surface
    val rc = VoxletNativeBridge.nativeAttachSurface(handle, surface, width, height)
    if (rc == 0) {
      surfaceReady = true
      syncFrameLoop()
    } else {
      onError?.invoke("Failed to attach Android Surface to wgpu (code $rc)")
    }
  }

  override fun onSurfaceTextureSizeChanged(st: SurfaceTexture, width: Int, height: Int) {
    if (handle != 0L && surfaceReady) {
      VoxletNativeBridge.nativeResize(handle, width, height)
    }
  }

  override fun onSurfaceTextureDestroyed(st: SurfaceTexture): Boolean {
    stopFrameLoop()
    surfaceReady = false
    activeSurface?.release()
    activeSurface = null
    return true
  }

  override fun onSurfaceTextureUpdated(st: SurfaceTexture) = Unit

  override fun onAttachedToWindow() {
    super.onAttachedToWindow()
    syncFrameLoop()
  }

  override fun onDetachedFromWindow() {
    stopFrameLoop()
    super.onDetachedFromWindow()
  }

  private fun syncFrameLoop() {
    val shouldRun = isAttachedToWindow && surfaceReady && !isPaused && handle != 0L
    if (shouldRun && !loopActive) {
      loopActive = true
      lastFrameNanos = 0L
      Choreographer.getInstance().postFrameCallback(this)
    } else if (!shouldRun && loopActive) {
      stopFrameLoop()
    }
  }

  private fun stopFrameLoop() {
    if (loopActive) {
      loopActive = false
      lastFrameNanos = 0L
      Choreographer.getInstance().removeFrameCallback(this)
    }
  }

  override fun doFrame(frameTimeNanos: Long) {
    if (!loopActive || handle == 0L || !surfaceReady) return
    val dtMs = if (lastFrameNanos > 0L) {
      ((frameTimeNanos - lastFrameNanos) / 1_000_000.0).coerceIn(1.0, 50.0).toFloat()
    } else {
      16.667f
    }
    lastFrameNanos = frameTimeNanos

    val rc = VoxletNativeBridge.nativeStepAndRender(handle, dtMs)
    if (rc != 0) {
      stopFrameLoop()
      onError?.invoke("Voxlet GPU frame render failed (code $rc)")
      return
    }
    pollPendingEvents()
    Choreographer.getInstance().postFrameCallback(this)
  }
}
