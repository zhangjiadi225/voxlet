//! C-ABI Exports (iOS `VoxletKit.xcframework` Swift `CAMetalLayer`, macOS, C++).

use std::ffi::{c_char, CStr};
#[cfg(any(target_os = "ios", target_os = "macos"))]
use std::ffi::c_void;
use std::ptr;
use std::slice;

use crate::runtime::VoxletEngineRuntime;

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

/// Loads a new `.vxc` bundle while smoothly morphing from the previous scene
/// (using zero-resampling dual-endpoint full-PBR morph for Surfel ↔ Surfel transitions).
///
/// # Safety
/// `handle` and `bytes_ptr` (`bytes_len` bytes) must be valid pointers.
#[no_mangle]
pub unsafe extern "C" fn voxlet_runtime_morph_to_vxc(
    handle: *mut VoxletEngineRuntime,
    bytes_ptr: *const u8,
    bytes_len: usize,
    duration_ms: f32,
    style: u8,
) -> i32 {
    if handle.is_null() || bytes_ptr.is_null() {
        return -1;
    }
    let rt = &mut *handle;
    let slice = slice::from_raw_parts(bytes_ptr, bytes_len);
    match rt.morph_to_vxc_bytes(slice, duration_ms, style) {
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
