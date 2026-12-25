use std::fs::{self, File};
use std::io::{self, BufReader, Error, ErrorKind};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use image::{ColorType, GrayImage, RgbImage, RgbaImage};
use serde::{de::DeserializeOwned, Serialize};
use voxlet_format::media::{BlobRef, PixelRect};

/// Content identity for local caching only. Never put this in BlobRef.sha256.
pub use voxlet_format::fnv1a_64 as content_hash;

pub(crate) fn invalid(msg: impl Into<String>) -> Error {
    Error::new(ErrorKind::InvalidData, msg.into())
}

pub(crate) fn check_id(id: &str) -> io::Result<()> {
    if id.trim().is_empty() || matches!(id, "." | "..") || id.contains(['/', '\\', ':', '\0']) {
        return Err(invalid(format!("invalid media identifier {id:?}")));
    }
    Ok(())
}

/// Resolve a manifest/adapter path without traversing parent directories or links.
pub fn local_path(root: &Path, rel: &str) -> io::Result<PathBuf> {
    if rel.is_empty() || rel.contains(['\\', ':']) {
        return Err(invalid(format!("invalid relative path {rel:?}")));
    }
    let mut path = root.to_owned();
    for part in Path::new(rel).components() {
        let Component::Normal(name) = part else {
            return Err(invalid(format!("path escapes media directory: {rel}")));
        };
        path.push(name);
        if path.is_symlink() {
            return Err(invalid(format!("unexpected symlink in media path {rel}")));
        }
    }
    Ok(path)
}

pub fn read_json<T: DeserializeOwned>(path: &Path) -> io::Result<T> {
    let file =
        File::open(path).map_err(|e| Error::new(e.kind(), format!("{}: {e}", path.display())))?;
    serde_json::from_reader(BufReader::new(file))
        .map_err(|e| invalid(format!("{}: {e}", path.display())))
}

fn make_parent(path: &Path) -> io::Result<()> {
    if let Some(p) = path.parent() {
        fs::create_dir_all(p)?;
    }
    Ok(())
}

/// A unique per-operation directory. Only directories created by this guard are removed.
pub struct ScratchDir(pub(crate) PathBuf);

impl ScratchDir {
    pub fn path(&self) -> &Path {
        &self.0
    }

    pub fn new(parent: &Path) -> io::Result<Self> {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        fs::create_dir_all(parent)?;
        loop {
            let path = parent.join(format!(
                ".media-{}-{}",
                std::process::id(),
                SEQ.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Ok(Self(path)),
                Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        }
    }

    /// Publish a newly created directory without merging it with stale files.
    pub fn publish(self, dest: &Path) -> io::Result<()> {
        if dest.is_symlink() || (dest.exists() && fs::read_dir(dest)?.next().is_some()) {
            return Err(Error::new(
                ErrorKind::AlreadyExists,
                format!("nonempty output {}", dest.display()),
            ));
        }
        fs::rename(&self.0, dest)
    }
}

impl Drop for ScratchDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub fn write_json<T: Serialize + ?Sized>(path: &Path, value: &T) -> io::Result<()> {
    let tmp = ScratchDir::new(path.parent().unwrap_or(Path::new(".")))?;
    let staged = tmp.0.join("manifest.json");
    fs::write(&staged, serde_json::to_vec_pretty(value)?)?;
    fs::rename(staged, path)
}

fn save_png(path: &Path, bytes: &[u8], (w, h): (u32, u32), color: ColorType) -> io::Result<()> {
    make_parent(path)?;
    image::save_buffer_with_format(path, bytes, w, h, color, image::ImageFormat::Png)
        .map_err(Error::other)
}

pub fn save_rgba8(path: &Path, img: &RgbaImage) -> io::Result<()> {
    save_png(path, img, img.dimensions(), ColorType::Rgba8)
}
pub fn save_rgb8(path: &Path, img: &RgbImage) -> io::Result<()> {
    save_png(path, img, img.dimensions(), ColorType::Rgb8)
}
pub fn save_alpha8(path: &Path, img: &GrayImage) -> io::Result<()> {
    save_png(path, img, img.dimensions(), ColorType::L8)
}
pub fn load_rgba8(path: &Path) -> io::Result<RgbaImage> {
    Ok(image::open(path).map_err(Error::other)?.into_rgba8())
}
pub fn load_rgb8(path: &Path) -> io::Result<RgbImage> {
    Ok(image::open(path).map_err(Error::other)?.into_rgb8())
}
pub fn load_alpha8(path: &Path) -> io::Result<GrayImage> {
    let img = image::open(path).map_err(Error::other)?;
    if img.color() != ColorType::L8 {
        return Err(invalid(format!(
            "expected grayscale alpha8 at {}",
            path.display()
        )));
    }
    Ok(img.into_luma8())
}

pub(crate) fn check_image(path: &Path, dims: [u32; 2]) -> io::Result<()> {
    let size =
        image::image_dimensions(path).map_err(|e| invalid(format!("{}: {e}", path.display())))?;
    if size != dims.into() {
        return Err(invalid(format!(
            "{}: expected {dims:?}, got {size:?}",
            path.display()
        )));
    }
    Ok(())
}

pub(crate) fn blob(rel_path: String, rect: PixelRect) -> BlobRef {
    BlobRef {
        rel_path,
        sha256: None,
        width: rect.width,
        height: rect.height,
    }
}

pub fn tight_alpha_bbox_nonzero(img: &RgbaImage, pad_px: u32) -> Option<PixelRect> {
    let (w, h) = img.dimensions();
    let (mut left, mut top, mut right, mut bottom) = (w, h, 0, 0);
    for (x, y, p) in img.enumerate_pixels() {
        if p[3] > 0 {
            left = left.min(x);
            top = top.min(y);
            right = right.max(x + 1);
            bottom = bottom.max(y + 1);
        }
    }
    if right == 0 {
        return None;
    }
    left = left.saturating_sub(pad_px);
    top = top.saturating_sub(pad_px);
    Some(PixelRect {
        x: left as i32,
        y: top as i32,
        width: right.saturating_add(pad_px).min(w) - left,
        height: bottom.saturating_add(pad_px).min(h) - top,
    })
}
