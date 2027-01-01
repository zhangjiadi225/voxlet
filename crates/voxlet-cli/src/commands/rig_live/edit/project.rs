//! Project persistence (`.vxedit`) for interactive particle-rig editing sessions.

use std::fs;
use std::io;
use std::path::{Component, Path};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use voxlet_sim::particle_rig::editing::{check_key, DriverState, History};
use voxlet_sim::particle_rig::{Driver, ParticleKey, Rig};

/// Current `.vxedit` project schema version.
const PROJECT_VERSION: u32 = 1;

/// Maximum `.vxedit` project file size accepted for save and load (16 MiB).
const MAX_PROJECT_FILE_BYTES: u64 = 16 * 1024 * 1024;

/// Maximum total length in bytes of a `.vxedit` project filename.
const MAX_PROJECT_NAME_LEN: usize = 80;

/// Required filename suffix for saved edit projects.
const PROJECT_EXTENSION: &str = ".vxedit";

/// Upper bound for the absolute procedural editor clock (seconds).
const MAX_EDITOR_TIME: f64 = 1e9;

/// Strict on-disk schema for `.vxedit` project snapshots.
///
/// Session edit revisions (`base`) are intentionally omitted so the owning
/// session advances its monotonic revision counter upon a successful load.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectFile {
    version: u32,
    asset: String,
    digest: String,
    history: History,
    selection: Option<ParticleKey>,
    driver: DriverState,
    time: f64,
}

/// Saves the current editing session state to `<dir>/<name>` atomically.
pub(super) fn save(s: &super::session::Session, name: &str) -> Result<(), String> {
    validate_project_name(name)?;
    ensure_real_dir(&s.dir)?;

    let time = s.editor.time();
    if !time.is_finite() || !(0.0..=MAX_EDITOR_TIME).contains(&time) {
        return Err(format!(
            "cannot save project: editor time {time} is out of range [0, {MAX_EDITOR_TIME}]"
        ));
    }

    let project = ProjectFile {
        version: PROJECT_VERSION,
        asset: s.editor.actor().rig().asset().to_string(),
        digest: s.digest.clone(),
        history: s.history.clone(),
        selection: s.selection.clone(),
        driver: s.driver.snapshot(),
        time,
    };

    let bytes = encode(&project, name)?;
    let dest = s.dir.join(name);
    check_regular_or_absent(&dest)?;
    super::super::files::write_regular_file_atomic(&dest, &bytes)
}

/// Loads and validates `<dir>/<name>`, atomically restoring session state without
/// modifying `s.base` (which is incremented by the session on success).
pub(super) fn load(s: &mut super::session::Session, name: &str) -> Result<(), String> {
    let rig = s.editor.actor().rig();
    let file = read_project(&s.dir, name, rig, &s.digest)?;

    file.history.validate(rig)?;
    if let Some(ref key) = file.selection {
        check_key(rig, key)?;
    }

    let restored_driver = Driver::restore(Arc::clone(&s.rig), file.driver)?;
    let restored_controls = restored_driver.values();
    let restored_layers = file.history.layers().to_vec();

    // Snapshot minimal editor state so a failed apply never leaves half-restored state.
    let prev_layers = s.editor.layers().to_vec();
    let prev_controls = s.editor.actor().controls().clone();
    let prev_time = s.editor.time();

    let apply_res = s
        .editor
        .set_layers(restored_layers)
        .and_then(|()| s.editor.evaluate(&restored_controls, file.time));
    if let Err(err) = apply_res {
        let _ = s.editor.set_layers(prev_layers);
        let _ = s.editor.evaluate(&prev_controls, prev_time);
        return Err(err);
    }

    s.driver = restored_driver;
    s.history = file.history;
    s.selection = file.selection;
    Ok(())
}

/// Migrates an existing `.vxedit` project bound to `old` onto a recompiled `new` rig,
/// writing `<dir>/<destination>` atomically without overwriting any existing file.
pub(super) fn migrate(
    dir: &Path,
    source: &str,
    destination: &str,
    old: (Arc<Rig>, String),
    new: (Arc<Rig>, String),
) -> Result<(), String> {
    validate_project_name(destination)?;

    let (old_rig, old_digest) = old;
    let (new_rig, new_digest) = new;
    let mut file = read_project(dir, source, &old_rig, &old_digest)?;

    file.history
        .validate_migration(&old_rig, &new_rig, file.selection.as_ref())?;
    Driver::restore(old_rig, file.driver.clone())?;
    Driver::restore(new_rig, file.driver.clone())?;

    file.digest = new_digest;
    let bytes = encode(&file, destination)?;
    check_real_dir(dir)?;
    let dest = dir.join(destination);
    super::super::files::write_new_file_atomic(&dest, &bytes)
}

/// Reads and validates the container, metadata, and clock fields of `<dir>/<name>`
/// against `rig` and `digest`.
fn read_project(dir: &Path, name: &str, rig: &Rig, digest: &str) -> Result<ProjectFile, String> {
    validate_project_name(name)?;
    check_real_dir(dir)?;

    let dest = dir.join(name);
    check_existing_regular_file(&dest)?;
    verify_within_dir(dir, &dest)?;

    let bytes = super::super::files::read_rig_file(&dest, MAX_PROJECT_FILE_BYTES)?;
    let file: ProjectFile = serde_json::from_slice(&bytes)
        .map_err(|e| format!("invalid project file '{}': {e}", dest.display()))?;

    if file.version != PROJECT_VERSION {
        return Err(format!(
            "unsupported project version {}: expected {PROJECT_VERSION}",
            file.version
        ));
    }
    if file.asset != rig.asset() {
        return Err(format!(
            "project asset mismatch: expected '{}', got '{}'",
            rig.asset(),
            file.asset
        ));
    }
    if file.digest != digest {
        return Err(format!(
            "project rig digest mismatch: expected '{digest}', got '{}'",
            file.digest
        ));
    }
    if !file.time.is_finite() || !(0.0..=MAX_EDITOR_TIME).contains(&file.time) {
        return Err(format!(
            "invalid project time {}: expected finite value in [0, {MAX_EDITOR_TIME}]",
            file.time
        ));
    }

    Ok(file)
}

/// Serializes `project` to JSON and enforces the `.vxedit` file size budget.
fn encode(project: &ProjectFile, name: &str) -> Result<Vec<u8>, String> {
    let bytes = serde_json::to_vec(project)
        .map_err(|e| format!("failed serializing project '{name}': {e}"))?;
    if bytes.len() as u64 > MAX_PROJECT_FILE_BYTES {
        return Err(format!(
            "project '{name}' exceeds maximum allowed size of {MAX_PROJECT_FILE_BYTES} bytes"
        ));
    }
    Ok(bytes)
}

/// Validates that `name` is a single safe basename matching `[A-Za-z0-9_-]+\.vxedit`
/// with total length at most 80 bytes.
fn validate_project_name(name: &str) -> Result<(), String> {
    if name.is_empty() {
        return Err("invalid project name: must not be empty".into());
    }
    if name.len() > MAX_PROJECT_NAME_LEN {
        return Err(format!(
            "invalid project name '{name}': exceeds maximum length of {MAX_PROJECT_NAME_LEN} bytes"
        ));
    }
    let Some(stem) = name.strip_suffix(PROJECT_EXTENSION) else {
        return Err(format!(
            "invalid project name '{name}': must end with '{PROJECT_EXTENSION}'"
        ));
    };
    if stem.is_empty() {
        return Err(format!(
            "invalid project name '{name}': stem before '{PROJECT_EXTENSION}' must not be empty"
        ));
    }
    if !stem
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return Err(format!(
            "invalid project name '{name}': only ASCII alphanumerics, '_', and '-' are allowed"
        ));
    }
    let mut components = Path::new(name).components();
    match (components.next(), components.next()) {
        (Some(Component::Normal(part)), None) if part == name => Ok(()),
        _ => Err(format!(
            "invalid project name '{name}': must be a single filename without path components"
        )),
    }
}

/// Ensures `dir` exists as a real directory (not a symlink, file, or special node).
fn ensure_real_dir(dir: &Path) -> Result<(), String> {
    // Strip trailing separators and `.` so `symlink_metadata` inspects a symlink itself.
    match fs::symlink_metadata(dir.components().as_path()) {
        Ok(meta) if meta.file_type().is_dir() => Ok(()),
        Ok(_) => Err(format!(
            "refusing non-directory output path '{}'",
            dir.display()
        )),
        Err(err) if err.kind() == io::ErrorKind::NotFound => {
            fs::create_dir_all(dir).map_err(|e| {
                format!("failed creating output directory '{}': {e}", dir.display())
            })?;
            check_real_dir(dir)
        }
        Err(err) => Err(format!(
            "failed inspecting output directory '{}': {err}",
            dir.display()
        )),
    }
}

/// Verifies that `dir` already exists as a real directory (not a symlink or other type).
fn check_real_dir(dir: &Path) -> Result<(), String> {
    // Strip trailing separators and `.` so `symlink_metadata` inspects a symlink itself.
    let meta = fs::symlink_metadata(dir.components().as_path()).map_err(|e| {
        format!(
            "failed inspecting output directory '{}': {e}",
            dir.display()
        )
    })?;
    if !meta.file_type().is_dir() {
        return Err(format!(
            "refusing non-directory output path '{}'",
            dir.display()
        ));
    }
    Ok(())
}

/// Rejects symlinks, directories, and special files at `dest` while allowing absent paths.
fn check_regular_or_absent(dest: &Path) -> Result<(), String> {
    match fs::symlink_metadata(dest) {
        Ok(meta) if meta.file_type().is_file() => Ok(()),
        Ok(meta) if meta.file_type().is_symlink() => Err(format!(
            "refusing symlink project path '{}'",
            dest.display()
        )),
        Ok(meta) if meta.file_type().is_dir() => Err(format!(
            "refusing directory project path '{}'",
            dest.display()
        )),
        Ok(_) => Err(format!(
            "refusing non-regular project path '{}'",
            dest.display()
        )),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(format!("failed inspecting '{}': {err}", dest.display())),
    }
}

/// Verifies that `dest` exists and is a regular file (rejecting symlinks, directories,
/// and special files such as FIFOs, sockets, or device nodes).
fn check_existing_regular_file(dest: &Path) -> Result<(), String> {
    let meta = fs::symlink_metadata(dest)
        .map_err(|e| format!("failed inspecting project '{}': {e}", dest.display()))?;
    if meta.file_type().is_symlink() {
        return Err(format!(
            "refusing to load symlink project '{}'",
            dest.display()
        ));
    }
    if meta.file_type().is_dir() {
        return Err(format!(
            "refusing to load directory project '{}'",
            dest.display()
        ));
    }
    if !meta.file_type().is_file() {
        return Err(format!(
            "refusing to load non-regular project '{}'",
            dest.display()
        ));
    }
    Ok(())
}

/// Confirms that the canonicalized `dest` resides directly inside canonicalized `dir`.
fn verify_within_dir(dir: &Path, dest: &Path) -> Result<(), String> {
    let dir_canon = fs::canonicalize(dir)
        .map_err(|e| format!("failed resolving output directory '{}': {e}", dir.display()))?;
    let dest_canon = fs::canonicalize(dest)
        .map_err(|e| format!("failed resolving project '{}': {e}", dest.display()))?;
    if dest_canon.parent() != Some(dir_canon.as_path()) {
        return Err(format!(
            "project '{}' resolves outside output directory '{}'",
            dest.display(),
            dir.display()
        ));
    }
    Ok(())
}
