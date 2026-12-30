//! Both 3D stages and simple compositors present premultiplied render targets.
mod device;

pub(super) use device::SharedDevice;
use std::rc::Rc;
use voxlet_gpu::composition::Compositor;
use wasm_bindgen::prelude::*;
use web_sys::HtmlCanvasElement;

pub(super) struct CanvasSurface {
    pub surface: wgpu::Surface<'static>,
    pub config: wgpu::SurfaceConfiguration,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub shared: Rc<SharedDevice>,
}

impl CanvasSurface {
    pub(super) async fn new(canvas: HtmlCanvasElement) -> Result<Self, JsValue> {
        let width = canvas.width().max(16);
        let height = canvas.height().max(16);
        let shared = SharedDevice::current();
        let surface = shared
            .instance
            .create_surface(wgpu::SurfaceTarget::Canvas(canvas))
            .map_err(|e| JsValue::from_str(&e.to_string()))?;
        let connection = shared.connect(&surface).await?;
        let caps = surface.get_capabilities(&connection.adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| !f.has_srgb_suffix())
            .or_else(|| caps.formats.first().copied())
            .unwrap_or(wgpu::TextureFormat::Rgba8Unorm);

        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width,
            height,
            color_space: wgpu::SurfaceColorSpace::Auto,
            present_mode: wgpu::PresentMode::Fifo,
            // Preserve transparent pixels and composited effects over page content.
            alpha_mode: wgpu::CompositeAlphaMode::PreMultiplied,
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
        };
        surface.configure(&connection.device, &config);

        Ok(Self {
            surface,
            config,
            device: connection.device.clone(),
            queue: connection.queue.clone(),
            shared,
        })
    }
}

#[wasm_bindgen]
pub struct WasmVoxletCompositor {
    layers: Compositor,
    output: CanvasSurface,
}

#[wasm_bindgen]
impl WasmVoxletCompositor {
    #[wasm_bindgen(js_name = createOnCanvas)]
    pub async fn create(canvas: HtmlCanvasElement) -> Result<WasmVoxletCompositor, JsValue> {
        let output = CanvasSurface::new(canvas).await?;
        let layers = Compositor::new(&output.device, output.config.format);
        Ok(Self { output, layers })
    }

    pub fn capture(&mut self, id: u32, canvas: HtmlCanvasElement) -> Result<(), JsValue> {
        let texture =
            self.layers
                .texture(&self.output.device, id, canvas.width(), canvas.height())?;
        self.output.queue.copy_external_image_to_texture(
            &wgpu::CopyExternalImageSourceInfo {
                source: wgpu::ExternalImageSource::HTMLCanvasElement(canvas),
                origin: wgpu::Origin2d::ZERO,
                flip_y: false,
            },
            wgpu::CopyExternalImageDestInfo {
                texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
                color_space: wgpu::PredefinedColorSpace::Srgb,
                premultiplied_alpha: true,
            },
            texture.size(),
        );
        Ok(())
    }

    #[wasm_bindgen(js_name = uploadGrid)]
    pub fn upload_grid(
        &mut self,
        id: u32,
        width: u32,
        height: u32,
        data: &[u8],
    ) -> Result<(), JsValue> {
        if u64::from(width) * u64::from(height) != data.len() as u64 / 4
            || !data.len().is_multiple_of(4)
        {
            return Err("Invalid layer grid size".into());
        }
        let texture = self
            .layers
            .texture(&self.output.device, id, width, height)?;
        self.output.queue.write_texture(
            texture.as_image_copy(),
            data,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: Some(height),
            },
            texture.size(),
        );
        Ok(())
    }

    pub fn remove(&mut self, id: u32) {
        self.layers.remove(id);
    }

    pub fn draw(&mut self, width: u32, height: u32, quads: &[f32]) -> Result<bool, JsValue> {
        use wgpu::CurrentSurfaceTexture as Surface;
        let CanvasSurface {
            surface,
            device,
            queue,
            config,
            ..
        } = &mut self.output;
        if width == 0 || height == 0 || width.max(height) > device.limits().max_texture_dimension_2d
        {
            return Err("Invalid compositor dimensions".into());
        }
        if (width, height) != (config.width, config.height) {
            config.width = width;
            config.height = height;
            surface.configure(device, config);
        }
        let frame = match surface.get_current_texture() {
            Surface::Success(frame) | Surface::Suboptimal(frame) => frame,
            Surface::Timeout | Surface::Occluded => return Ok(false),
            Surface::Outdated => {
                surface.configure(device, config);
                return Ok(false);
            }
            Surface::Lost | Surface::Validation => {
                return Err("Cannot acquire compositor surface".into())
            }
        };
        let target = frame.texture.create_view(&Default::default());
        self.layers.render(device, queue, &target, quads)?;
        queue.present(frame);
        Ok(true)
    }
}
