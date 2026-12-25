//! Only decoded input textures count against this budget. Render targets are canvas-sized.
use super::particle::LayerDraw;
use crate::GpuError;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Component, Path, PathBuf};
use std::time::Instant;
use voxlet_format::media::{BlobRef, ReconstructionMode, Visibility};
use voxlet_sim::media::MediaFramePlan;

pub const DEFAULT_BUDGET_BYTES: usize = 256 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TexturePlane {
    Color,
    Alpha,
    Emission,
    Mask,
    Source,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct MediaTextureKey {
    pub asset_revision: u64,
    pub layer_id: String,
    pub frame_id: u32,
    pub plane: TexturePlane,
}

struct Entry {
    view: wgpu::TextureView,
    bytes: usize,
    last_used: u64,
    identity: u64,
}

pub struct MediaTexturePool {
    entries: HashMap<MediaTextureKey, Entry>,
    budget: usize,
    allocated: usize,
    peak: usize,
    clock: u64,
}

impl Default for MediaTexturePool {
    fn default() -> Self {
        Self::new(DEFAULT_BUDGET_BYTES)
    }
}

fn blob_path(root: &Path, blob: &BlobRef) -> Result<PathBuf, GpuError> {
    if blob.rel_path.contains(['\\', ':']) {
        return Err(GpuError::Media("invalid relative media path".into()));
    }
    checked_path(root, Path::new(&blob.rel_path))
}

fn checked_path(root: &Path, relative: &Path) -> Result<PathBuf, GpuError> {
    if relative.as_os_str().is_empty() {
        return Err(GpuError::Media("invalid relative media path".into()));
    }
    let mut path = root.to_owned();
    for part in relative.components() {
        let Component::Normal(name) = part else {
            return Err(GpuError::Media("invalid relative media path".into()));
        };
        path.push(name);
        if path.is_symlink() {
            return Err(GpuError::Media("unexpected link in media path".into()));
        }
    }
    Ok(path)
}

pub(super) struct PlaneFiles {
    size: [u32; 2],
    path: PathBuf,
    alpha: Option<PathBuf>,
}

pub(super) struct DecodedPlane {
    pub identity: u64,
    pub rgba: image::RgbaImage,
}

impl PlaneFiles {
    // Different project roots and replaced files may share the same manifest revision.
    fn identity(&self) -> Result<u64, GpuError> {
        let mut identity = DefaultHasher::new();
        self.size.hash(&mut identity);
        for file in std::iter::once(&self.path).chain(&self.alpha) {
            file.hash(&mut identity);
            let meta = file
                .metadata()
                .map_err(|e| GpuError::Media(format!("{}: {e}", file.display())))?;
            meta.len().hash(&mut identity);
            meta.modified().ok().hash(&mut identity);
        }
        Ok(identity.finish())
    }

    fn decode(&self) -> Result<image::RgbaImage, GpuError> {
        let size = self.size;
        let read = |file: &Path| {
            let img = image::open(file)
                .map_err(|e| GpuError::Media(format!("{}: {e}", file.display())))?;
            if [img.width(), img.height()] != size {
                return Err(GpuError::Media(format!(
                    "{}: expected {size:?}",
                    file.display()
                )));
            }
            Ok(img)
        };
        let mut rgba = read(&self.path)?.into_rgba8();
        if let Some(alpha) = &self.alpha {
            let matte = read(alpha)?;
            let gray = matte
                .as_luma8()
                .ok_or_else(|| GpuError::Media("expected grayscale Alpha8".into()))?;
            for (p, a) in rgba.pixels_mut().zip(gray.pixels()) {
                p[3] = a[0];
            }
        }
        Ok(rgba)
    }
}

/// Indices refer to the original immutable plan. None denotes the full source frame.
pub(super) struct LayerInputs<T> {
    pub layer: Option<usize>,
    pub draw: LayerDraw,
    pub color: T,
    pub emission: Option<T>,
    pub mask: Option<T>,
}

impl<T> LayerInputs<T> {
    pub fn map<U>(
        self,
        mut load: impl FnMut(TexturePlane, T) -> Result<U, GpuError>,
    ) -> Result<LayerInputs<U>, GpuError> {
        let plane = if self.layer.is_some() {
            TexturePlane::Color
        } else {
            TexturePlane::Source
        };
        Ok(LayerInputs {
            layer: self.layer,
            draw: self.draw,
            color: load(plane, self.color)?,
            emission: self
                .emission
                .map(|p| load(TexturePlane::Emission, p))
                .transpose()?,
            mask: self.mask.map(|p| load(TexturePlane::Mask, p)).transpose()?,
        })
    }
}

pub(super) fn plan_inputs(
    root: &Path,
    plan: &MediaFramePlan,
    source_frame_path: Option<&Path>,
) -> Result<Vec<LayerInputs<PlaneFiles>>, GpuError> {
    if plan.reconstruction_mode == ReconstructionMode::SourceReference
        || (plan.reconstruction_mode == ReconstructionMode::DenseParticleField
            && plan.layers.is_empty())
    {
        let source = source_frame_path
            .ok_or_else(|| GpuError::Media("source frame path required".into()))?;
        // Explicit source files may be outside the manifest. Check every component
        // beneath the project root for local frames, including intermediate links.
        let path = match source.strip_prefix(root) {
            Ok(rel) => checked_path(root, rel)?,
            Err(_)
                if source.is_symlink()
                    || source.components().any(|c| c == Component::ParentDir) =>
            {
                return Err(GpuError::Media("invalid source frame path".into()));
            }
            Err(_) => source.to_owned(),
        };
        return Ok(vec![LayerInputs {
            layer: None,
            draw: if plan.reconstruction_mode == ReconstructionMode::SourceReference {
                LayerDraw::Source
            } else {
                LayerDraw::AlignedDense
            },
            color: PlaneFiles {
                size: plan.canvas,
                path,
                alpha: None,
            },
            emission: None,
            mask: None,
        }]);
    }

    let mut layers = Vec::new();
    for (index, layer) in plan.layers.iter().enumerate() {
        let sample = &layer.sample;
        if !(layer.visible && layer.opacity > 0. && sample.visibility != Visibility::Occluded) {
            continue;
        }
        let draw = LayerDraw::for_layer(plan, layer)?;
        let size = [sample.rect.width, sample.rect.height];
        let files = |blob: &BlobRef, size| -> Result<_, GpuError> {
            Ok(PlaneFiles {
                size,
                path: blob_path(root, blob)?,
                alpha: None,
            })
        };
        let color = sample
            .color
            .as_ref()
            .ok_or_else(|| GpuError::Media("visible layer missing color".into()))?;
        let mut color = files(color, size)?;
        color.alpha = sample
            .alpha
            .as_ref()
            .map(|b| blob_path(root, b))
            .transpose()?;
        let emission = sample
            .emission
            .as_ref()
            .map(|b| files(b, size))
            .transpose()?;
        let mask = match draw {
            LayerDraw::Field(i) => plan.fields[i].spec.as_ref().and_then(|s| s.mask.as_ref()),
            _ => None,
        }
        .map(|b| files(b, [b.width, b.height]))
        .transpose()?;
        layers.push(LayerInputs {
            layer: Some(index),
            draw,
            color,
            emission,
            mask,
        });
    }
    layers.sort_by_key(|l| plan.layers[l.layer.unwrap()].z_order);
    Ok(layers)
}

/// Pixels and the exact plan they were decoded for. No file access is needed on submission.
pub struct PredecodedFrame {
    pub(super) plan: MediaFramePlan,
    pub(super) layers: Vec<LayerInputs<DecodedPlane>>,
    pub decode_ms: f64,
}

pub fn decode_plan_planes(
    root_dir: &Path,
    plan: &MediaFramePlan,
    source_frame_path: Option<&Path>,
) -> Result<PredecodedFrame, GpuError> {
    let start = Instant::now();
    let layers = plan_inputs(root_dir, plan, source_frame_path)?
        .into_iter()
        .map(|layer| {
            layer.map(|_, files| {
                Ok(DecodedPlane {
                    identity: files.identity()?,
                    rgba: files.decode()?,
                })
            })
        })
        .collect::<Result<_, _>>()?;
    Ok(PredecodedFrame {
        plan: plan.clone(),
        layers,
        decode_ms: start.elapsed().as_secs_f64() * 1000.,
    })
}

pub(super) fn check_size(device: &wgpu::Device, size: [u32; 2]) -> Result<(), GpuError> {
    let max = device.limits().max_texture_dimension_2d;
    if size.iter().any(|&n| n == 0 || n > max) {
        return Err(GpuError::Media(format!(
            "invalid texture size {size:?}, device limit {max}"
        )));
    }
    Ok(())
}

pub(super) fn texture(
    device: &wgpu::Device,
    [width, height]: [u32; 2],
    label: &str,
    format: wgpu::TextureFormat,
    usage: wgpu::TextureUsages,
) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage,
        view_formats: &[],
    })
}

impl MediaTexturePool {
    pub fn new(budget_bytes: usize) -> Self {
        Self {
            entries: HashMap::new(),
            budget: budget_bytes,
            allocated: 0,
            peak: 0,
            clock: 0,
        }
    }

    pub fn allocated_bytes(&self) -> usize {
        self.allocated
    }
    pub fn peak_bytes(&self) -> usize {
        self.peak
    }

    fn remove(&mut self, key: &MediaTextureKey) {
        if let Some(entry) = self.entries.remove(key) {
            self.allocated -= entry.bytes;
        }
    }

    pub(super) fn load(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        key: MediaTextureKey,
        files: PlaneFiles,
        decode_ms: &mut f64,
    ) -> Result<wgpu::TextureView, GpuError> {
        let start = Instant::now();
        let identity = files.identity()?;
        *decode_ms += start.elapsed().as_secs_f64() * 1000.;
        self.get_or_upload(device, queue, key, files.size, identity, || {
            let start = Instant::now();
            let rgba = files.decode()?;
            *decode_ms += start.elapsed().as_secs_f64() * 1000.;
            Ok(rgba)
        })
    }

    pub(super) fn load_predecoded(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        key: MediaTextureKey,
        plane: DecodedPlane,
    ) -> Result<wgpu::TextureView, GpuError> {
        let size = [plane.rgba.width(), plane.rgba.height()];
        self.get_or_upload(device, queue, key, size, plane.identity, || Ok(plane.rgba))
    }

    fn get_or_upload(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        key: MediaTextureKey,
        size: [u32; 2],
        identity: u64,
        pixels: impl FnOnce() -> Result<image::RgbaImage, GpuError>,
    ) -> Result<wgpu::TextureView, GpuError> {
        check_size(device, size)?;
        let [w, h] = size;
        let bytes = w as usize * h as usize * 4;
        if bytes > self.budget {
            return Err(GpuError::Media(format!(
                "{bytes} byte input exceeds {} byte pool budget",
                self.budget
            )));
        }
        self.clock += 1;
        if let Some(e) = self.entries.get_mut(&key) {
            if identity == e.identity {
                e.last_used = self.clock;
                return Ok(e.view.clone());
            }
        }
        let rgba = pixels()?;
        self.remove(&key);
        while self.allocated > self.budget - bytes {
            let oldest = self
                .entries
                .iter()
                .min_by_key(|(_, e)| e.last_used)
                .unwrap()
                .0
                .clone();
            self.remove(&oldest);
        }
        let tex = texture(
            device,
            size,
            "media-input",
            wgpu::TextureFormat::Rgba8Unorm,
            wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        );
        queue.write_texture(
            tex.as_image_copy(),
            &rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(w * 4),
                rows_per_image: Some(h),
            },
            tex.size(),
        );
        let view = tex.create_view(&Default::default());
        self.entries.insert(
            key,
            Entry {
                view: view.clone(),
                bytes,
                last_used: self.clock,
                identity,
            },
        );
        self.allocated += bytes;
        self.peak = self.peak.max(self.allocated);
        Ok(view)
    }
}

#[cfg(test)]
impl MediaTexturePool {
    pub(super) fn cached_view(&self, key: &MediaTextureKey) -> wgpu::TextureView {
        self.entries[key].view.clone()
    }

    pub(super) fn contains_frame(&self, id: u32) -> bool {
        self.entries.keys().any(|key| key.frame_id == id)
    }
}
