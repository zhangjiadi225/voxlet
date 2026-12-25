//! Only decoded input textures count against this budget. Render targets are canvas-sized.
use crate::GpuError;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Component, Path, PathBuf};
use voxlet_format::media::BlobRef;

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

pub(super) fn blob_path(root: &Path, blob: &BlobRef) -> Result<PathBuf, GpuError> {
    if blob.rel_path.is_empty() || blob.rel_path.contains(['\\', ':']) {
        return Err(GpuError::Media("invalid relative media path".into()));
    }
    let mut path = root.to_owned();
    for part in Path::new(&blob.rel_path).components() {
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
        size: [u32; 2],
        path: &Path,
        alpha: Option<&Path>,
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
        // Different project roots and replaced files may share the same manifest revision.
        let mut identity = DefaultHasher::new();
        size.hash(&mut identity);
        for file in std::iter::once(path).chain(alpha) {
            file.hash(&mut identity);
            let meta = file
                .metadata()
                .map_err(|e| GpuError::Media(format!("{}: {e}", file.display())))?;
            meta.len().hash(&mut identity);
            meta.modified().ok().hash(&mut identity);
        }
        let identity = identity.finish();
        self.clock += 1;
        if let Some(e) = self.entries.get_mut(&key) {
            if identity == e.identity {
                e.last_used = self.clock;
                return Ok(e.view.clone());
            }
        }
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
        let mut rgba = read(path)?.into_rgba8();
        if let Some(alpha) = alpha {
            let matte = read(alpha)?;
            let gray = matte
                .as_luma8()
                .ok_or_else(|| GpuError::Media("expected grayscale Alpha8".into()))?;
            for (p, a) in rgba.pixels_mut().zip(gray.pixels()) {
                p[3] = a[0];
            }
        }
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
    pub(super) fn contains_frame(&self, id: u32) -> bool {
        self.entries.keys().any(|key| key.frame_id == id)
    }
}
