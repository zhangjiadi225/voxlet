//! File I/O and atomic frame-output helpers for `voxlet rig-live`.

use std::fs;
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// Maximum `.vxrig` asset file size accepted by the CLI (512 MiB).
pub(super) const MAX_RIG_FILE_BYTES: u64 = 512 * 1024 * 1024;

static FRAME_TMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Reads a `.vxrig` asset file while enforcing a hard byte-length cap before decoding.
pub(super) fn read_rig_file(path: &Path, max_bytes: u64) -> Result<Vec<u8>, String> {
    let file =
        fs::File::open(path).map_err(|e| format!("failed opening '{}': {e}", path.display()))?;
    let meta = file
        .metadata()
        .map_err(|e| format!("failed inspecting '{}': {e}", path.display()))?;
    if meta.len() > max_bytes {
        return Err(format!(
            "asset '{}' exceeds maximum allowed size of {} bytes",
            path.display(),
            max_bytes
        ));
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    file.take(max_bytes.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|e| format!("failed reading '{}': {e}", path.display()))?;
    if bytes.len() as u64 > max_bytes {
        return Err(format!(
            "asset '{}' exceeds maximum allowed size of {} bytes",
            path.display(),
            max_bytes
        ));
    }
    Ok(bytes)
}

/// Atomically writes `bytes` to `dest` via a sibling temporary file in the same directory.
/// Refuses non-regular targets (such as symlinks or directories) and preserves any existing
/// regular file on failure.
pub(super) fn write_regular_file_atomic(dest: &Path, bytes: &[u8]) -> Result<(), String> {
    let parent = parent_dir(dest)?;
    check_target_is_regular_or_absent(dest)?;

    let tmp_path = write_sibling_temp_file(parent, bytes)?;

    if let Err(err) = check_target_is_regular_or_absent(dest) {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }

    if let Err(err) = fs::rename(&tmp_path, dest) {
        let _ = fs::remove_file(&tmp_path);
        return Err(format!(
            "failed committing frame '{}': {err}",
            dest.display()
        ));
    }
    Ok(())
}

/// Atomically creates a new file at `dest` via a sibling temporary file in the same directory.
/// Refuses to overwrite any existing entry (regular file, case-insensitive alias, symlink,
/// hard link, directory, or concurrent writer).
pub(super) fn write_new_file_atomic(dest: &Path, bytes: &[u8]) -> Result<(), String> {
    let parent = parent_dir(dest)?;
    let tmp_path = write_sibling_temp_file(parent, bytes)?;

    let link_res = fs::hard_link(&tmp_path, dest);
    let _ = fs::remove_file(&tmp_path);
    link_res.map_err(|err| {
        if err.kind() == io::ErrorKind::AlreadyExists {
            format!("refusing to overwrite existing path '{}'", dest.display())
        } else {
            format!("failed committing '{}': {err}", dest.display())
        }
    })
}

fn parent_dir(dest: &Path) -> Result<&Path, String> {
    dest.parent()
        .filter(|p| !p.as_os_str().is_empty())
        .ok_or_else(|| format!("output path '{}' has no parent directory", dest.display()))
}

fn write_sibling_temp_file(dir: &Path, bytes: &[u8]) -> Result<PathBuf, String> {
    let (tmp_path, mut tmp_file) = create_sibling_temp_file(dir)?;
    let write_res = tmp_file.write_all(bytes).and_then(|()| tmp_file.flush());
    drop(tmp_file);
    if let Err(err) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(format!(
            "failed writing temporary file '{}': {err}",
            tmp_path.display()
        ));
    }
    Ok(tmp_path)
}

fn check_target_is_regular_or_absent(dest: &Path) -> Result<(), String> {
    match fs::symlink_metadata(dest) {
        Ok(meta) if meta.file_type().is_file() => Ok(()),
        Ok(_) => Err(format!(
            "refusing to overwrite non-regular file '{}'",
            dest.display()
        )),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(format!("failed inspecting '{}': {err}", dest.display())),
    }
}

fn create_sibling_temp_file(dir: &Path) -> Result<(PathBuf, fs::File), String> {
    let pid = std::process::id();
    for _ in 0..64 {
        let seq = FRAME_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let candidate = dir.join(format!(".voxlet-rig-live-{pid}-{seq}.tmp"));
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(file) => return Ok((candidate, file)),
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(err) => {
                return Err(format!(
                    "failed creating temporary file in '{}': {err}",
                    dir.display()
                ));
            }
        }
    }
    Err(format!(
        "failed allocating unique temporary file in '{}'",
        dir.display()
    ))
}

/// Validates that `name` is a safe, single-component PNG filename with no path traversal.
pub(super) fn validate_frame_name(name: &str) -> Result<(), String> {
    if name.is_empty() {
        return Err("invalid 'frame': filename must not be empty".into());
    }
    if name.contains('/')
        || name.contains('\\')
        || name.contains('\0')
        || name.chars().any(char::is_control)
    {
        return Err(format!(
            "invalid 'frame' '{name}': must be a single filename without path separators"
        ));
    }
    let path = Path::new(name);
    let mut components = path.components();
    match (components.next(), components.next()) {
        (Some(Component::Normal(part)), None) if part == name => {}
        _ => {
            return Err(format!(
                "invalid 'frame' '{name}': must be a single filename without path components"
            ));
        }
    }
    if !path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("png"))
    {
        return Err(format!(
            "invalid 'frame' '{name}': filename must end with .png"
        ));
    }
    Ok(())
}
