//! Persistent headless GPU frame output for `voxlet rig-edit`.

use std::fs;
use std::io;
use std::path::Path;

use image::{ImageFormat, RgbaImage};
use voxlet_sim::particle_rig::Actor;

/// Persistent headless GPU output target for a single `Actor` instance.
///
/// The underlying GPU renderer is initialized lazily on the first frame write
/// and reused across subsequent draws for the same actor.
#[derive(Default)]
pub(super) struct Output {
    gpu: Option<super::super::render::Output>,
}

impl Output {
    /// Renders `actor` via the persistent GPU output and atomically writes `name`
    /// as a PNG inside `dir`.
    ///
    /// Existing files are left untouched if validation, rendering, PNG encoding,
    /// or atomic replacement fails.
    pub(super) fn write(&mut self, actor: &Actor, dir: &Path, name: &str) -> Result<(), String> {
        super::super::files::validate_frame_name(name)?;
        let gpu = match &mut self.gpu {
            Some(gpu) => gpu,
            None => self.gpu.insert(super::super::render::Output::new(actor)?),
        };
        let rgba = gpu.rgba(actor)?;
        let [width, height] = actor.rig().size();
        write_png_atomic(dir, name, width, height, rgba)
    }
}

/// Encodes `rgba` as PNG in memory and atomically commits it to `dir/name`.
fn write_png_atomic(
    dir: &Path,
    name: &str,
    width: u32,
    height: u32,
    rgba: Vec<u8>,
) -> Result<(), String> {
    super::super::files::validate_frame_name(name)?;
    let image = RgbaImage::from_raw(width, height, rgba)
        .ok_or_else(|| format!("rendered buffer size mismatch for {width}x{height} RGBA frame"))?;
    let mut png_bytes = Vec::new();
    image
        .write_to(&mut io::Cursor::new(&mut png_bytes), ImageFormat::Png)
        .map_err(|e| format!("failed encoding PNG frame '{name}': {e}"))?;

    fs::create_dir_all(dir)
        .map_err(|e| format!("failed creating output directory '{}': {e}", dir.display()))?;
    let dest = dir.join(name);
    super::super::files::write_regular_file_atomic(&dest, &png_bytes)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::{write_png_atomic, Output};

    #[test]
    fn default_output_starts_uninitialized() {
        let output = Output::default();
        assert!(output.gpu.is_none());
    }

    #[test]
    fn write_png_atomic_writes_and_preserves_existing_file_on_failure() {
        let dir = crate::commands::TempWorkDir::new("rig-edit-output").unwrap();
        let initial_rgba = vec![
            255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255,
        ];
        write_png_atomic(&dir.0, "frame.png", 2, 2, initial_rgba).unwrap();

        let dest = dir.0.join("frame.png");
        let original = fs::read(&dest).unwrap();
        assert!(original.starts_with(b"\x89PNG\r\n\x1a\n"));

        // A failing write (buffer size mismatch) must not overwrite the existing file.
        assert!(write_png_atomic(&dir.0, "frame.png", 2, 2, vec![0; 4]).is_err());
        assert_eq!(fs::read(&dest).unwrap(), original);

        // An invalid filename must be rejected without touching existing files.
        assert!(write_png_atomic(&dir.0, "../escape.png", 2, 2, vec![0; 16]).is_err());
        assert_eq!(fs::read(&dest).unwrap(), original);
    }
}
