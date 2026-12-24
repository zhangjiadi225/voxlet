//! NSH-inspired Cross-Platform Host Embedding FFI (`voxlet-ffi`).
//!
//! Exposes a unified, zero-per-frame-bridge engine runtime across:
//! 1. **Apple C-ABI (`VoxletKit.xcframework`)**: Attaches `wgpu` Metal directly onto iOS/macOS `CAMetalLayer`,
//!    loads `.vxc` bundles, receives JSON `packet` patches, and steps smoothly from `CADisplayLink`.
//! 2. **Android JNI (`voxlet.aar`)**: Attaches `wgpu` Vulkan/GLES directly onto `ANativeWindow` from
//!    Android `TextureView`/`Surface`, driven by `Choreographer` with native touch forwarding.
//! 3. **WebAssembly (`@voxlet/web`)**: Mounts `wgpu` WebGPU (or WebGL2 fallback) directly onto `<canvas>`.

use std::collections::HashMap;
use std::ffi::{c_char, CStr};
#[cfg(any(target_os = "ios", target_os = "macos", target_os = "android"))]
use std::ffi::c_void;
use std::ptr;
use std::slice;

use serde_json::{json, Value};
use voxlet_format::{VoxletLimits, VoxletWorldBundle};
use voxlet_gpu::VoxletGpuRenderer;
use voxlet_sim::VoxletSimulation;

pub struct EmbeddedSurfaceState {
    pub instance: wgpu::Instance,
    pub surface: wgpu::Surface<'static>,
    pub config: wgpu::SurfaceConfiguration,
    pub renderer: VoxletGpuRenderer,
}

pub struct VoxletEngineRuntime {
    pub limits: VoxletLimits,
    pub sim: Option<VoxletSimulation>,
    pub gpu: Option<EmbeddedSurfaceState>,
    pub pixel_upscale: u32,
    pub last_error: Option<String>,
    frame_deltas: Vec<u32>,
    particle_cache: HashMap<u32, Value>,
}

fn count_frame_pixel_delta(a: &[u8], b: &[u8]) -> u32 {
    let n = a.len().min(b.len()) / 4;
    let mut diff = 0u32;
    for i in 0..n {
        let o = i * 4;
        let aa = a[o + 3] >= 128;
        let ba = b[o + 3] >= 128;
        let rgb_diff = (a[o] as i32 - b[o] as i32).abs()
            + (a[o + 1] as i32 - b[o + 1] as i32).abs()
            + (a[o + 2] as i32 - b[o + 2] as i32).abs();
        if aa != ba || (aa && rgb_diff > 36) {
            diff += 1;
        }
    }
    diff
}

fn compute_frame_particles(
    width: usize,
    height: usize,
    frame: &[u8],
    delta_from_prev: u32,
) -> Value {
    let total_cells = width.saturating_mul(height);
    if total_cells == 0 || frame.len() < total_cells * 4 {
        return json!({
            "width": width,
            "height": height,
            "totalCells": total_cells,
            "activeCount": 0,
            "coveragePct": 0.0,
            "bbox": [0, 0, 0, 0],
            "centroid": [0.0, 0.0],
            "deltaFromPrev": delta_from_prev,
            "dominantColors": [],
            "sampleParticles": [],
        });
    }

    let mut active_count = 0u32;
    let mut min_x = width;
    let mut min_y = height;
    let mut max_x = 0usize;
    let mut max_y = 0usize;
    let mut sum_x = 0.0f64;
    let mut sum_y = 0.0f64;
    let mut buckets: HashMap<u16, (u32, u64, u64, u64)> = HashMap::new();
    let mut active_coords: Vec<(usize, usize, [u8; 4])> = Vec::with_capacity(total_cells / 2);

    for y in 0..height {
        let row = y * width;
        for x in 0..width {
            let o = (row + x) * 4;
            let a = frame[o + 3];
            if a < 128 {
                continue;
            }
            let r = frame[o];
            let g = frame[o + 1];
            let b = frame[o + 2];
            active_count += 1;
            if x < min_x {
                min_x = x;
            }
            if y < min_y {
                min_y = y;
            }
            if x > max_x {
                max_x = x;
            }
            if y > max_y {
                max_y = y;
            }
            sum_x += x as f64;
            sum_y += y as f64;
            let key = (((r >> 4) as u16) << 8) | (((g >> 4) as u16) << 4) | ((b >> 4) as u16);
            let entry = buckets.entry(key).or_insert((0, 0, 0, 0));
            entry.0 += 1;
            entry.1 += r as u64;
            entry.2 += g as u64;
            entry.3 += b as u64;
            active_coords.push((x, y, [r, g, b, a]));
        }
    }

    let (bbox, centroid, coverage_pct) = if active_count == 0 {
        ([0usize, 0, 0, 0], [0.0f64, 0.0], 0.0f64)
    } else {
        (
            [min_x, min_y, max_x, max_y],
            [
                ((sum_x / active_count as f64) * 10.0).round() / 10.0,
                ((sum_y / active_count as f64) * 10.0).round() / 10.0,
            ],
            ((active_count as f64 / total_cells as f64) * 1000.0).round() / 10.0,
        )
    };

    let mut color_list: Vec<(u32, u8, u8, u8)> = buckets
        .into_values()
        .map(|(cnt, sr, sg, sb)| {
            let c = cnt.max(1) as u64;
            (cnt, (sr / c) as u8, (sg / c) as u8, (sb / c) as u8)
        })
        .collect();
    color_list.sort_by_key(|a| std::cmp::Reverse(a.0));
    let dominant_colors: Vec<Value> = color_list
        .into_iter()
        .take(6)
        .map(|(cnt, r, g, b)| {
            let pct = if active_count > 0 {
                ((cnt as f64 / active_count as f64) * 1000.0).round() / 10.0
            } else {
                0.0
            };
            json!({
                "hex": format!("#{r:02x}{g:02x}{b:02x}"),
                "r": r,
                "g": g,
                "b": b,
                "count": cnt,
                "pct": pct,
            })
        })
        .collect();

    let max_samples = 120usize;
    let stride = if active_coords.len() > max_samples {
        active_coords.len() as f64 / max_samples as f64
    } else {
        1.0
    };
    let mut sample_particles = Vec::with_capacity(active_coords.len().min(max_samples));
    let sample_n = active_coords.len().min(max_samples);
    for s in 0..sample_n {
        let idx = ((s as f64) * stride).floor() as usize;
        let idx = idx.min(active_coords.len() - 1);
        let (x, y, [r, g, b, a]) = active_coords[idx];
        sample_particles.push(json!({
            "idx": idx,
            "x": x,
            "y": y,
            "r": r,
            "g": g,
            "b": b,
            "a": a,
            "hex": format!("#{r:02x}{g:02x}{b:02x}"),
        }));
    }

    json!({
        "width": width,
        "height": height,
        "totalCells": total_cells,
        "activeCount": active_count,
        "coveragePct": coverage_pct,
        "bbox": bbox,
        "centroid": centroid,
        "deltaFromPrev": delta_from_prev,
        "dominantColors": dominant_colors,
        "sampleParticles": sample_particles,
    })
}

impl VoxletEngineRuntime {
    pub fn new(max_memory_mb: u32, pixel_upscale: u32) -> Self {
        let mut limits = VoxletLimits::default();
        if max_memory_mb > 0 {
            limits.max_uncompressed_bytes = (max_memory_mb as usize) * 1024 * 1024;
        }
        Self {
            limits,
            sim: None,
            gpu: None,
            pixel_upscale: pixel_upscale.max(1),
            last_error: None,
            frame_deltas: Vec::new(),
            particle_cache: HashMap::new(),
        }
    }

    pub fn load_vxc_bytes(&mut self, bytes: &[u8]) -> Result<(), String> {
        let bundle =
            VoxletWorldBundle::decode_vxc(bytes, &self.limits).map_err(|e| e.to_string())?;
        if let Some(gpu) = &mut self.gpu {
            gpu.renderer.upload_bundle(&bundle);
        }
        self.particle_cache.clear();
        self.frame_deltas.clear();
        if let Some(card) = bundle.cards.first() {
            let frames = &card.rgba_frames;
            self.frame_deltas.resize(frames.len(), 0);
            if let Some(rig) = bundle.rigs.first() {
                for clip in &rig.clips {
                    let Some(kfs) = clip.tracks.first().map(|t| &t.keyframes) else {
                        continue;
                    };
                    for i in 1..kfs.len() {
                        let pf = kfs[i - 1].frame_index as usize;
                        let cf = kfs[i].frame_index as usize;
                        if pf < frames.len() && cf < frames.len() {
                            self.frame_deltas[cf] =
                                count_frame_pixel_delta(&frames[pf], &frames[cf]);
                        }
                    }
                }
            } else {
                for i in 1..frames.len() {
                    self.frame_deltas[i] = count_frame_pixel_delta(&frames[i - 1], &frames[i]);
                }
            }
        }
        self.sim = Some(VoxletSimulation::new(bundle));
        Ok(())
    }

    pub fn inspection_meta_json(&self) -> String {
        let Some(sim) = &self.sim else {
            return "{}".to_string();
        };
        let bundle = &sim.bundle;
        let actor_id = bundle
            .actors
            .first()
            .map(|a| a.id.as_str())
            .unwrap_or("");
        let (card_w, card_h, total_frames) = bundle
            .cards
            .first()
            .map(|c| (c.width as u32, c.height as u32, c.frame_count() as u32))
            .unwrap_or((0, 0, 0));
        let clips: Vec<Value> = bundle
            .rigs
            .first()
            .map(|rig| {
                rig.clips
                    .iter()
                    .map(|c| {
                        let keyframe_indices: Vec<u32> = c
                            .tracks
                            .first()
                            .map(|t| t.keyframes.iter().map(|k| k.frame_index as u32).collect())
                            .unwrap_or_default();
                        let start_frame = keyframe_indices.first().copied().unwrap_or(0);
                        json!({
                            "id": c.id,
                            "durationMs": c.duration_ms,
                            "frameCount": keyframe_indices.len().max(1),
                            "startFrame": start_frame,
                            "keyframeIndices": keyframe_indices,
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();

        json!({
            "bundleId": bundle.meta.id,
            "title": bundle.meta.title,
            "cardWidth": card_w,
            "cardHeight": card_h,
            "totalFrames": total_frames,
            "actorId": actor_id,
            "clips": clips,
            "frameDeltas": self.frame_deltas,
        })
        .to_string()
    }

    pub fn frame_rgba_bytes(&self, frame_index: u32) -> Vec<u8> {
        let Some(sim) = &self.sim else {
            return Vec::new();
        };
        let Some(card) = sim.bundle.cards.first() else {
            return Vec::new();
        };
        card.rgba_frames
            .get(frame_index as usize)
            .cloned()
            .unwrap_or_default()
    }

    pub fn frame_particles_json(&mut self, frame_index: u32) -> String {
        if let Some(cached) = self.particle_cache.get(&frame_index) {
            return cached.to_string();
        }
        let Some(sim) = &self.sim else {
            return "null".to_string();
        };
        let Some(card) = sim.bundle.cards.first() else {
            return "null".to_string();
        };
        let delta = self
            .frame_deltas
            .get(frame_index as usize)
            .copied()
            .unwrap_or(0);
        let computed = card
            .rgba_frames
            .get(frame_index as usize)
            .map(|f| compute_frame_particles(card.width as usize, card.height as usize, f, delta))
            .unwrap_or_else(|| json!(null));
        if computed.is_object() {
            self.particle_cache.insert(frame_index, computed.clone());
        }
        computed.to_string()
    }

    pub fn playback_telemetry_json(&mut self) -> String {
        let Some(sim) = &self.sim else {
            return "{}".to_string();
        };
        let Some(pb) = sim.primary_actor_playback() else {
            return "{}".to_string();
        };

        json!({
            "actorId": pb.actor_id,
            "clipId": pb.clip_id,
            "durationMs": pb.duration_ms,
            "progress": pb.progress,
            "clipClockMs": pb.clip_clock_ms,
            "localFrameIdx": pb.local_frame_idx,
            "frameCount": pb.frame_count,
            "globalFrameIdx": pb.global_frame_idx,
            "prevFrameIdx": pb.prev_frame_idx,
            "frameBlend": pb.frame_blend,
            "morphActive": pb.morph_active,
            "paused": pb.paused,
            "timeScale": pb.time_scale,
            "shatterAmount": pb.shatter_amount,
            "shatterMode": pb.shatter_mode,
            "particles": null,
        })
        .to_string()
    }

    pub fn receive_packet(&mut self, json_packet: &str) -> Result<(), String> {
        let Some(sim) = &mut self.sim else {
            return Err("no bundle loaded".into());
        };
        sim.receive_packet_json(json_packet)
    }

    pub fn attach_surface(
        &mut self,
        instance: wgpu::Instance,
        surface: wgpu::Surface<'static>,
        width: u32,
        height: u32,
    ) -> Result<(), String> {
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: Some(&surface),
            force_fallback_adapter: false,
        }))
        .ok_or_else(|| "no compatible GPU adapter for surface".to_string())?;

        let (device, queue) = pollster::block_on(adapter.request_device(
            &wgpu::DeviceDescriptor {
                label: Some("voxlet-embedded-device"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::default(),
                memory_hints: wgpu::MemoryHints::Performance,
            },
            None,
        ))
        .map_err(|e| e.to_string())?;

        let caps = surface.get_capabilities(&adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| !f.is_srgb())
            .or_else(|| caps.formats.first().copied())
            .unwrap_or(wgpu::TextureFormat::Bgra8Unorm);

        let alpha_mode = caps
            .alpha_modes
            .iter()
            .copied()
            .find(|m| *m == wgpu::CompositeAlphaMode::PreMultiplied)
            .or_else(|| caps.alpha_modes.first().copied())
            .unwrap_or(wgpu::CompositeAlphaMode::Auto);

        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: width.max(16),
            height: height.max(16),
            present_mode: wgpu::PresentMode::Fifo,
            alpha_mode,
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
        };
        surface.configure(&device, &config);

        let mut renderer =
            VoxletGpuRenderer::with_device(device, queue, format, self.pixel_upscale);
        if let Some(sim) = &self.sim {
            renderer.upload_bundle(&sim.bundle);
        }

        self.gpu = Some(EmbeddedSurfaceState {
            instance,
            surface,
            config,
            renderer,
        });
        Ok(())
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        if let Some(gpu) = &mut self.gpu {
            let w = width.max(16);
            let h = height.max(16);
            if gpu.config.width != w || gpu.config.height != h {
                gpu.config.width = w;
                gpu.config.height = h;
                gpu.surface.configure(&gpu.renderer.device, &gpu.config);
            }
        }
    }

    pub fn step_and_render(&mut self, dt_ms: f32) -> Result<(), String> {
        let Some(sim) = &mut self.sim else {
            return Ok(());
        };
        let snap = sim.step(dt_ms);
        let Some(gpu) = &mut self.gpu else {
            return Ok(());
        };

        let frame = match gpu.surface.get_current_texture() {
            Ok(f) => f,
            Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
                gpu.surface.configure(&gpu.renderer.device, &gpu.config);
                return Ok(());
            }
            Err(e) => return Err(format!("surface acquire failed: {e}")),
        };
        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        gpu.renderer.render_to_view(
            &sim.bundle,
            &snap,
            &view,
            gpu.config.width,
            gpu.config.height,
        );
        frame.present();
        Ok(())
    }

    pub fn drain_events_json(&mut self) -> Option<String> {
        let sim = self.sim.as_mut()?;
        let events = sim.drain_events();
        if events.is_empty() {
            None
        } else {
            serde_json::to_string(&events).ok()
        }
    }
}

// ============================================================================
// 1. C-ABI Exports (iOS `VoxletKit.xcframework` Swift `CAMetalLayer`, macOS, C++)
// ============================================================================

#[no_mangle]
pub extern "C" fn voxlet_runtime_create(
    max_memory_mb: u32,
    pixel_upscale: u32,
) -> *mut VoxletEngineRuntime {
    Box::into_raw(Box::new(VoxletEngineRuntime::new(
        max_memory_mb,
        pixel_upscale,
    )))
}

/// # Safety
/// `handle` must be a valid pointer returned by `voxlet_runtime_create`.
#[no_mangle]
pub unsafe extern "C" fn voxlet_runtime_destroy(handle: *mut VoxletEngineRuntime) {
    if !handle.is_null() {
        drop(Box::from_raw(handle));
    }
}

/// # Safety
/// `handle` and `bytes_ptr` (`bytes_len` bytes) must be valid pointers.
#[no_mangle]
pub unsafe extern "C" fn voxlet_runtime_load_vxc(
    handle: *mut VoxletEngineRuntime,
    bytes_ptr: *const u8,
    bytes_len: usize,
) -> i32 {
    if handle.is_null() || bytes_ptr.is_null() {
        return -1;
    }
    let rt = &mut *handle;
    let slice = slice::from_raw_parts(bytes_ptr, bytes_len);
    match rt.load_vxc_bytes(slice) {
        Ok(()) => 0,
        Err(e) => {
            rt.last_error = Some(e);
            -2
        }
    }
}

/// Attaches a native Apple `CAMetalLayer*` (`UIView.layer` on iOS or `NSView.layer` on macOS).
///
/// # Safety
/// `handle` must be a valid `VoxletEngineRuntime*`, and `ca_metal_layer` must be a live `CAMetalLayer*`.
#[cfg(any(target_os = "ios", target_os = "macos"))]
#[no_mangle]
pub unsafe extern "C" fn voxlet_runtime_attach_metal_layer(
    handle: *mut VoxletEngineRuntime,
    ca_metal_layer: *mut c_void,
    width: u32,
    height: u32,
) -> i32 {
    if handle.is_null() || ca_metal_layer.is_null() {
        return -1;
    }
    let rt = &mut *handle;
    let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
        backends: wgpu::Backends::METAL,
        ..Default::default()
    });
    let surface_res =
        instance.create_surface_unsafe(wgpu::SurfaceTargetUnsafe::CoreAnimationLayer(ca_metal_layer));
    let surface = match surface_res {
        Ok(s) => s,
        Err(e) => {
            rt.last_error = Some(e.to_string());
            return -2;
        }
    };
    match rt.attach_surface(instance, surface, width, height) {
        Ok(()) => 0,
        Err(e) => {
            rt.last_error = Some(e);
            -3
        }
    }
}

/// # Safety
/// `handle` must be a valid `VoxletEngineRuntime*`.
#[no_mangle]
pub unsafe extern "C" fn voxlet_runtime_resize(
    handle: *mut VoxletEngineRuntime,
    width: u32,
    height: u32,
) {
    if !handle.is_null() {
        (*handle).resize(width, height);
    }
}

/// # Safety
/// `handle` must be valid and `packet_cstr` must be a null-terminated UTF-8 JSON string.
#[no_mangle]
pub unsafe extern "C" fn voxlet_runtime_send_packet(
    handle: *mut VoxletEngineRuntime,
    packet_cstr: *const c_char,
) -> i32 {
    if handle.is_null() || packet_cstr.is_null() {
        return -1;
    }
    let rt = &mut *handle;
    let Ok(s) = CStr::from_ptr(packet_cstr).to_str() else {
        return -2;
    };
    match rt.receive_packet(s) {
        Ok(()) => 0,
        Err(e) => {
            rt.last_error = Some(e);
            -3
        }
    }
}

/// # Safety
/// `handle` must be valid.
#[no_mangle]
pub unsafe extern "C" fn voxlet_runtime_step_and_render(
    handle: *mut VoxletEngineRuntime,
    dt_ms: f32,
) -> i32 {
    if handle.is_null() {
        return -1;
    }
    let rt = &mut *handle;
    match rt.step_and_render(dt_ms) {
        Ok(()) => 0,
        Err(e) => {
            rt.last_error = Some(e);
            -2
        }
    }
}

/// Writes pending JSON events into `out_buf` (null-terminated). Returns byte length written (`0` if none).
///
/// # Safety
/// `handle` and `out_buf` (`out_cap` bytes) must be valid.
#[no_mangle]
pub unsafe extern "C" fn voxlet_runtime_poll_events(
    handle: *mut VoxletEngineRuntime,
    out_buf: *mut u8,
    out_cap: usize,
) -> i32 {
    if handle.is_null() || out_buf.is_null() || out_cap < 2 {
        return 0;
    }
    let rt = &mut *handle;
    let Some(json) = rt.drain_events_json() else {
        return 0;
    };
    let bytes = json.as_bytes();
    let copy_len = bytes.len().min(out_cap - 1);
    ptr::copy_nonoverlapping(bytes.as_ptr(), out_buf, copy_len);
    *out_buf.add(copy_len) = 0;
    copy_len as i32
}

// ============================================================================
// 2. Android JNI Exports (`com.voxlet.VoxletNativeBridge` for `voxlet.aar`)
// ============================================================================

#[cfg(target_os = "android")]
mod android_jni {
    use super::*;
    use jni::objects::{JByteArray, JClass, JObject, JString};
    use jni::sys::{jint, jlong};
    use jni::JNIEnv;
    use std::ptr::NonNull;

    #[no_mangle]
    pub extern "system" fn Java_com_voxlet_VoxletNativeBridge_nativeCreate(
        _env: JNIEnv,
        _class: JClass,
        max_memory_mb: jint,
        pixel_upscale: jint,
    ) -> jlong {
        voxlet_runtime_create(max_memory_mb.max(0) as u32, pixel_upscale.max(1) as u32) as jlong
    }

    #[no_mangle]
    pub unsafe extern "system" fn Java_com_voxlet_VoxletNativeBridge_nativeDestroy(
        _env: JNIEnv,
        _class: JClass,
        handle: jlong,
    ) {
        voxlet_runtime_destroy(handle as *mut VoxletEngineRuntime);
    }

    #[no_mangle]
    pub unsafe extern "system" fn Java_com_voxlet_VoxletNativeBridge_nativeLoadVxc(
        env: JNIEnv,
        _class: JClass,
        handle: jlong,
        data: JByteArray,
    ) -> jint {
        let Ok(bytes) = env.convert_byte_array(data) else {
            return -1;
        };
        voxlet_runtime_load_vxc(
            handle as *mut VoxletEngineRuntime,
            bytes.as_ptr(),
            bytes.len(),
        )
    }

    #[no_mangle]
    pub unsafe extern "system" fn Java_com_voxlet_VoxletNativeBridge_nativeAttachSurface(
        env: JNIEnv,
        _class: JClass,
        handle: jlong,
        surface_obj: JObject,
        width: jint,
        height: jint,
    ) -> jint {
        if handle == 0 || surface_obj.is_null() {
            return -1;
        }
        let window_ptr = ndk_sys::ANativeWindow_fromSurface(env.get_raw(), surface_obj.as_raw());
        let Some(nn_win) = NonNull::new(window_ptr as *mut c_void) else {
            return -2;
        };
        let rt = &mut *(handle as *mut VoxletEngineRuntime);
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::VULKAN | wgpu::Backends::GL,
            ..Default::default()
        });
        let raw_handle = wgpu::rwh::AndroidNdkWindowHandle::new(nn_win);
        let target = wgpu::SurfaceTargetUnsafe::RawHandle {
            raw_display_handle: wgpu::rwh::RawDisplayHandle::Android(
                wgpu::rwh::AndroidDisplayHandle::new(),
            ),
            raw_window_handle: wgpu::rwh::RawWindowHandle::AndroidNdk(raw_handle),
        };
        let Ok(surface) = instance.create_surface_unsafe(target) else {
            return -3;
        };
        match rt.attach_surface(instance, surface, width as u32, height as u32) {
            Ok(()) => 0,
            Err(e) => {
                rt.last_error = Some(e);
                -4
            }
        }
    }

    #[no_mangle]
    pub unsafe extern "system" fn Java_com_voxlet_VoxletNativeBridge_nativeResize(
        _env: JNIEnv,
        _class: JClass,
        handle: jlong,
        width: jint,
        height: jint,
    ) {
        voxlet_runtime_resize(
            handle as *mut VoxletEngineRuntime,
            width.max(1) as u32,
            height.max(1) as u32,
        );
    }

    #[no_mangle]
    pub unsafe extern "system" fn Java_com_voxlet_VoxletNativeBridge_nativeSendPacket(
        mut env: JNIEnv,
        _class: JClass,
        handle: jlong,
        packet: JString,
    ) -> jint {
        if handle == 0 {
            return -1;
        }
        let Ok(rust_str) = env.get_string(&packet) else {
            return -2;
        };
        let rt = &mut *(handle as *mut VoxletEngineRuntime);
        match rt.receive_packet(&rust_str.to_string_lossy()) {
            Ok(()) => 0,
            Err(_) => -3,
        }
    }

    #[no_mangle]
    pub unsafe extern "system" fn Java_com_voxlet_VoxletNativeBridge_nativeStepAndRender(
        _env: JNIEnv,
        _class: JClass,
        handle: jlong,
        dt_ms: f32,
    ) -> jint {
        voxlet_runtime_step_and_render(handle as *mut VoxletEngineRuntime, dt_ms)
    }
}

// ============================================================================
// 3. WebAssembly `wasm-bindgen` Exports (`@voxlet/web` + `apps/studio`)
// ============================================================================

#[cfg(target_arch = "wasm32")]
mod wasm_bindings {
    use super::*;
    use wasm_bindgen::prelude::*;
    use web_sys::HtmlCanvasElement;

    #[wasm_bindgen]
    pub struct WasmVoxletEngine {
        runtime: VoxletEngineRuntime,
    }

    #[wasm_bindgen]
    impl WasmVoxletEngine {
        #[wasm_bindgen(js_name = createOnCanvas)]
        pub async fn create_on_canvas(
            canvas: HtmlCanvasElement,
            pixel_upscale: u32,
        ) -> Result<WasmVoxletEngine, JsValue> {
            let width = canvas.width().max(16);
            let height = canvas.height().max(16);
            let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
                backends: wgpu::Backends::BROWSER_WEBGPU,
                ..Default::default()
            });
            let surface = instance
                .create_surface(wgpu::SurfaceTarget::Canvas(canvas))
                .map_err(|e| JsValue::from_str(&e.to_string()))?;

            let adapter = instance
                .request_adapter(&wgpu::RequestAdapterOptions {
                    power_preference: wgpu::PowerPreference::HighPerformance,
                    compatible_surface: Some(&surface),
                    force_fallback_adapter: false,
                })
                .await
                .ok_or_else(|| JsValue::from_str("No WebGPU adapter available"))?;

            let (device, queue) = adapter
                .request_device(
                    &wgpu::DeviceDescriptor {
                        label: Some("voxlet-web-device"),
                        required_features: wgpu::Features::empty(),
                        required_limits: wgpu::Limits::default()
                            .using_resolution(adapter.limits()),
                        memory_hints: wgpu::MemoryHints::Performance,
                    },
                    None,
                )
                .await
                .map_err(|e| JsValue::from_str(&e.to_string()))?;

            let caps = surface.get_capabilities(&adapter);
            let format = caps
                .formats
                .iter()
                .copied()
                .find(|f| !f.is_srgb())
                .or_else(|| caps.formats.first().copied())
                .unwrap_or(wgpu::TextureFormat::Rgba8Unorm);

            let config = wgpu::SurfaceConfiguration {
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                format,
                width,
                height,
                present_mode: wgpu::PresentMode::Fifo,
                alpha_mode: caps
                    .alpha_modes
                    .first()
                    .copied()
                    .unwrap_or(wgpu::CompositeAlphaMode::Auto),
                view_formats: vec![],
                desired_maximum_frame_latency: 2,
            };
            surface.configure(&device, &config);

            let renderer = VoxletGpuRenderer::with_device(device, queue, format, pixel_upscale);
            let mut runtime = VoxletEngineRuntime::new(128, pixel_upscale);
            runtime.gpu = Some(EmbeddedSurfaceState {
                instance,
                surface,
                config,
                renderer,
            });
            Ok(WasmVoxletEngine { runtime })
        }

        #[wasm_bindgen(js_name = loadVxc)]
        pub fn load_vxc(&mut self, bytes: &[u8]) -> Result<(), JsValue> {
            self.runtime
                .load_vxc_bytes(bytes)
                .map_err(|e| JsValue::from_str(&e))
        }

        #[wasm_bindgen(js_name = sendPacket)]
        pub fn send_packet(&mut self, json_packet: &str) -> Result<(), JsValue> {
            self.runtime
                .receive_packet(json_packet)
                .map_err(|e| JsValue::from_str(&e))
        }

        #[wasm_bindgen]
        pub fn resize(&mut self, width: u32, height: u32) {
            self.runtime.resize(width, height);
        }

        #[wasm_bindgen(js_name = stepAndRender)]
        pub fn step_and_render(&mut self, dt_ms: f32) -> Result<Option<String>, JsValue> {
            self.runtime
                .step_and_render(dt_ms)
                .map_err(|e| JsValue::from_str(&e))?;
            Ok(self.runtime.drain_events_json())
        }

        #[wasm_bindgen(js_name = getInspectionMetaJson)]
        pub fn get_inspection_meta_json(&self) -> String {
            self.runtime.inspection_meta_json()
        }

        #[wasm_bindgen(js_name = getPlaybackTelemetryJson)]
        pub fn get_playback_telemetry_json(&mut self) -> String {
            self.runtime.playback_telemetry_json()
        }

        #[wasm_bindgen(js_name = getFrameRgba)]
        pub fn get_frame_rgba(&self, frame_index: u32) -> Vec<u8> {
            self.runtime.frame_rgba_bytes(frame_index)
        }

        #[wasm_bindgen(js_name = getFrameParticlesJson)]
        pub fn get_frame_particles_json(&mut self, frame_index: u32) -> String {
            self.runtime.frame_particles_json(frame_index)
        }
    }
}
