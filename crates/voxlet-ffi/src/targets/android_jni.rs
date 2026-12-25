//! Android JNI Exports (`com.voxlet.VoxletNativeBridge` for `voxlet.aar`).

use std::ffi::c_void;
use std::ptr::NonNull;

use jni::objects::{JByteArray, JClass, JObject, JString};
use jni::sys::{jint, jlong, jstring};
use jni::JNIEnv;

use crate::runtime::VoxletEngineRuntime;
use crate::targets::c_abi::{
    voxlet_runtime_create, voxlet_runtime_destroy, voxlet_runtime_load_vxc,
    voxlet_runtime_morph_to_vxc, voxlet_runtime_resize, voxlet_runtime_step_and_render,
};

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
pub unsafe extern "system" fn Java_com_voxlet_VoxletNativeBridge_nativeMorphToVxc(
    env: JNIEnv,
    _class: JClass,
    handle: jlong,
    data: JByteArray,
    duration_ms: f32,
    style: jint,
) -> jint {
    let Ok(bytes) = env.convert_byte_array(data) else {
        return -1;
    };
    voxlet_runtime_morph_to_vxc(
        handle as *mut VoxletEngineRuntime,
        bytes.as_ptr(),
        bytes.len(),
        duration_ms,
        style.clamp(0, 255) as u8,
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

#[no_mangle]
pub unsafe extern "system" fn Java_com_voxlet_VoxletNativeBridge_nativePollEvents<'local>(
    env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
) -> jstring {
    if handle == 0 {
        return std::ptr::null_mut();
    }
    let rt = &mut *(handle as *mut VoxletEngineRuntime);
    let Some(json) = rt.drain_events_json() else {
        return std::ptr::null_mut();
    };
    env.new_string(json)
        .map(|s| s.into_raw())
        .unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub unsafe extern "system" fn Java_com_voxlet_VoxletNativeBridge_nativeSetPixelUpscale(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    pixel_upscale: jint,
) {
    if handle != 0 {
        let rt = &mut *(handle as *mut VoxletEngineRuntime);
        rt.set_pixel_upscale(pixel_upscale.max(1) as u32);
    }
}

#[no_mangle]
pub unsafe extern "system" fn Java_com_voxlet_VoxletNativeBridge_nativeCompileExec<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    request_json: JString<'local>,
) -> jstring {
    let response = match env.get_string(&request_json) {
        Ok(s) => crate::runtime::compiler::execute_compiler_json(&s.to_string_lossy()),
        Err(e) => format!(r#"{{"ok":false,"error":"failed reading JNI request string: {e}"}}"#),
    };
    env.new_string(response)
        .map(|s| s.into_raw())
        .unwrap_or(std::ptr::null_mut())
}
