//! WebAssembly `wasm-bindgen` Exports (`@voxlet/web` + `apps/studio`).

use voxlet_gpu::VoxletGpuRenderer;
use wasm_bindgen::prelude::*;
use web_sys::HtmlCanvasElement;

use crate::runtime::{EmbeddedSurfaceState, VoxletEngineRuntime};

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
                    required_limits: wgpu::Limits::default().using_resolution(adapter.limits()),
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
        let mut runtime = VoxletEngineRuntime::new(256, pixel_upscale);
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
