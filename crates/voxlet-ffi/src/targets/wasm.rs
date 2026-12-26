//! WebAssembly `wasm-bindgen` Exports (`@voxlet/web` + `apps/studio`).

#[cfg(feature = "web-compiler")]
mod authoring;

#[cfg(feature = "web-compiler")]
use voxlet_compiler::{
    convert_glb_bytes_to_surfel_vxc_with_options, convert_glb_bytes_to_vxc,
    convert_image_bytes_to_vxc, craft_pixel_grid_to_vxc, ImageConvertOptions, PixelGridRecipe,
};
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
            // wgpu 24's browser backend lists only Opaque in capabilities,
            // but configure() supports premultiplied WebGPU canvases. Opaque
            // forces every readback alpha to 255, even for transparent PNGs.
            alpha_mode: wgpu::CompositeAlphaMode::PreMultiplied,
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

    #[wasm_bindgen(js_name = morphToVxc)]
    pub fn morph_to_vxc(
        &mut self,
        bytes: &[u8],
        duration_ms: f32,
        style: u8,
    ) -> Result<(), JsValue> {
        self.runtime
            .morph_to_vxc_bytes(bytes, duration_ms, style)
            .map_err(|e| JsValue::from_str(&e))
    }

    #[wasm_bindgen(js_name = setPixelUpscale)]
    pub fn set_pixel_upscale(&mut self, upscale: u32) {
        self.runtime.set_pixel_upscale(upscale);
    }

    /// Match the CLI's raw shading mode on this canvas, including replayed frames.
    #[wasm_bindgen(js_name = setRawSurfelColor)]
    pub fn set_raw_surfel_color(&mut self, enabled: bool) {
        if let Some(gpu) = &mut self.runtime.gpu {
            gpu.renderer.set_raw_surfel_color(enabled);
        }
    }

    /// Studio pins both settings for a calibration. Omit them to resume automatic drawing.
    #[wasm_bindgen(js_name = setSurfelSampling)]
    pub fn set_surfel_sampling(
        &mut self,
        detail: Option<String>,
        budget: Option<u32>,
    ) -> Result<(), JsValue> {
        use voxlet_format::surfel::SurfelDetail;
        let tier = match detail.as_deref() {
            Some("full") => Some(SurfelDetail::Full),
            Some("coarse") => Some(SurfelDetail::Coarse),
            None => None,
            _ => return Err(JsValue::from_str("Unknown surface detail")),
        };
        if let Some(gpu) = &mut self.runtime.gpu {
            gpu.renderer.set_surfel_detail(tier);
            gpu.renderer.set_max_surfel_points_per_frame(
                budget.unwrap_or(voxlet_gpu::surfel_rt::DEFAULT_MAX_SURFEL_POINTS_PER_FRAME),
            );
        }
        Ok(())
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

    #[wasm_bindgen(js_name = stepDeterministic)]
    pub fn step_deterministic(&mut self, dt_ms: f32) -> Result<String, JsValue> {
        self.runtime
            .step_deterministic(dt_ms)
            .map_err(|e| JsValue::from_str(&e))
    }

    #[wasm_bindgen(js_name = getInspectionMetaJson)]
    pub fn get_inspection_meta_json(&self) -> String {
        self.runtime.inspection_meta_json()
    }

    #[wasm_bindgen(js_name = getLiveLayersJson)]
    pub fn get_live_layers_json(&self, actor_id: &str) -> String {
        self.runtime.live_layers_json(actor_id)
    }

    #[wasm_bindgen(js_name = setLayerOverrideJson)]
    pub fn set_layer_override_json(
        &mut self,
        actor_id: &str,
        part: &str,
        edit_json: &str,
    ) -> Result<(), JsValue> {
        self.runtime
            .set_layer_override_json(actor_id, part, edit_json)
            .map_err(|e| JsValue::from_str(&e))
    }

    #[wasm_bindgen(js_name = getPlaybackTelemetryJson)]
    pub fn get_playback_telemetry_json(&mut self) -> String {
        self.runtime.playback_telemetry_json()
    }

    #[wasm_bindgen(js_name = getActorPoseJson)]
    pub fn get_actor_pose_json(&mut self, actor_id: &str, surface_id: &str) -> String {
        self.runtime.actor_pose_json(actor_id, surface_id)
    }

    #[wasm_bindgen(js_name = getActorPoseForViewJson)]
    pub fn get_actor_pose_for_view_json(
        &mut self,
        actor_id: &str,
        surface_id: &str,
        view_json: &str,
    ) -> String {
        self.runtime
            .actor_pose_for_view_json(actor_id, surface_id, view_json)
    }

    #[wasm_bindgen(js_name = getRuntimeCapabilitiesJson)]
    pub fn get_runtime_capabilities_json(&self) -> String {
        self.runtime.runtime_capabilities_json()
    }

    #[wasm_bindgen(js_name = inspectJson)]
    pub fn inspect_json(&mut self, request_json: &str) -> String {
        VoxletEngineRuntime::inspect_json(Some(&mut self.runtime), request_json)
    }

    #[wasm_bindgen(js_name = resetPoseComparison)]
    pub fn reset_pose_comparison(&mut self) {
        self.runtime.reset_pose_comparison();
    }

    #[wasm_bindgen(js_name = getFrameRgba)]
    pub fn get_frame_rgba(&self, frame_index: u32) -> Vec<u8> {
        self.runtime.frame_rgba_bytes(frame_index)
    }

    #[wasm_bindgen(js_name = getFrameParticlesJson)]
    pub fn get_frame_particles_json(&mut self, frame_index: u32) -> String {
        self.runtime.frame_particles_json(frame_index)
    }

    #[wasm_bindgen(js_name = setInspectActor)]
    pub fn set_inspect_actor(&mut self, actor_id: &str) {
        self.runtime.set_actor_inspection_target(actor_id);
    }

    #[wasm_bindgen(js_name = pickActorAt)]
    pub fn pick_actor_at(&self, ndc_x: f32, ndc_y: f32, aspect: f32) -> Option<String> {
        self.runtime.pick_actor_at_ndc(ndc_x, ndc_y, aspect)
    }

    #[wasm_bindgen(js_name = getSpeechBubblesJson)]
    pub fn get_speech_bubbles_json(&self) -> String {
        self.runtime.speech_bubbles_json()
    }
}

#[cfg(feature = "web-compiler")]
#[wasm_bindgen(js_name = craftPixelToVxc)]
pub fn craft_pixel_to_vxc(recipe_json: &str) -> Result<Vec<u8>, JsValue> {
    let recipe: PixelGridRecipe = serde_json::from_str(recipe_json)
        .map_err(|e| JsValue::from_str(&format!("invalid pixel_grid recipe JSON: {e}")))?;
    let (bytes, _report) =
        craft_pixel_grid_to_vxc(&recipe).map_err(|e| JsValue::from_str(&e.to_string()))?;
    Ok(bytes)
}

#[cfg(feature = "web-compiler")]
#[wasm_bindgen(js_name = convertImageToVxc)]
pub fn convert_image_to_vxc(image_bytes: &[u8], config_json: &str) -> Result<Vec<u8>, JsValue> {
    let opts: ImageConvertOptions = serde_json::from_str(config_json)
        .map_err(|e| JsValue::from_str(&format!("invalid image convert config: {e}")))?;
    let (bytes, _report) = convert_image_bytes_to_vxc(image_bytes, &opts)
        .map_err(|e| JsValue::from_str(&e.to_string()))?;
    Ok(bytes)
}

#[cfg(feature = "web-compiler")]
#[wasm_bindgen(js_name = convertMeshToVxc)]
pub fn convert_mesh_to_vxc(
    glb_bytes: &[u8],
    id: &str,
    resolution: u16,
) -> Result<Vec<u8>, JsValue> {
    let (bytes, _report) = convert_glb_bytes_to_vxc(glb_bytes, id, resolution)
        .map_err(|e| JsValue::from_str(&e.to_string()))?;
    Ok(bytes)
}

#[cfg(feature = "web-compiler")]
#[wasm_bindgen(js_name = convertMeshToSurfelVxc)]
pub fn convert_mesh_to_surfel_vxc(
    glb_bytes: &[u8],
    id: &str,
    resolution: u16,
    outline_enabled: bool,
    retarget_presets: Option<bool>,
) -> Result<Vec<u8>, JsValue> {
    let (bytes, _report) = convert_glb_bytes_to_surfel_vxc_with_options(
        glb_bytes,
        id,
        resolution,
        outline_enabled,
        retarget_presets.unwrap_or(false),
    )
    .map_err(|e| JsValue::from_str(&e.to_string()))?;
    Ok(bytes)
}
