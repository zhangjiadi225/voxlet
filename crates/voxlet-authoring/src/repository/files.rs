use serde::{de::DeserializeOwned, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};
use voxlet_compiler::media::storage;
use voxlet_format::fnv1a_64;

pub(super) const WORLD_ASSETS: &str = ".world-assets";

pub(super) fn path(root: &Path, relative: &str) -> Result<PathBuf, String> {
    storage::local_path(root, relative).map_err(|e| e.to_string())
}
pub(super) fn index_path(root: &Path) -> Result<PathBuf, String> {
    path(root, "entity-build.json")
}
pub(super) fn read<T: DeserializeOwned>(file: &Path) -> Result<T, String> {
    storage::read_json(file).map_err(|e| e.to_string())
}

// Closing one descriptor alone may leave a duplicate (e.g. during a
// concurrent process launch) holding the file lock past this transaction.
pub(super) struct Writer(std::fs::File);

impl Drop for Writer {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

pub(super) fn lock(root: &Path) -> Result<Writer, String> {
    voxlet_compiler::entity::lock_entity_directory(root).map(Writer)
}

fn record_path(root: &Path, id: &str) -> Result<PathBuf, String> {
    if id.len() != 16 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("invalid record identifier".into());
    }
    path(root, &format!("records/{id}.json"))
}
pub(super) fn store(root: &Path, item: &impl Serialize) -> Result<String, String> {
    let bytes = serde_json::to_vec_pretty(item).map_err(|e| e.to_string())?;
    let id = format!("{:016x}", fnv1a_64(&bytes));
    let p = record_path(root, &id)?;
    if p.exists() {
        if fs::read(p).map_err(|e| e.to_string())? != bytes {
            return Err("record changed on disk".into());
        }
    } else {
        storage::write_bytes(&p, &bytes).map_err(|e| e.to_string())?;
    }
    Ok(id)
}

pub(super) fn record_bytes(root: &Path, id: &str) -> Result<Vec<u8>, String> {
    let bytes = fs::read(record_path(root, id)?).map_err(|e| e.to_string())?;
    if format!("{:016x}", fnv1a_64(&bytes)) != id {
        return Err("changed revision record".into());
    }
    Ok(bytes)
}

pub(super) fn record<T: DeserializeOwned>(root: &Path, id: &str) -> Result<T, String> {
    serde_json::from_slice(&record_bytes(root, id)?).map_err(|e| e.to_string())
}

fn calibration_path(root: &Path, id: &str) -> Result<PathBuf, String> {
    if id.len() != 16 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("invalid calibration revision identifier".into());
    }
    path(root, &format!("calibrations/{id}.json"))
}

pub(super) fn store_calibration(root: &Path, item: &impl Serialize) -> Result<String, String> {
    // This must match CalibrationProject::revision_id, including whitespace.
    let bytes = serde_json::to_vec(item).map_err(|e| e.to_string())?;
    let id = format!("{:016x}", fnv1a_64(&bytes));
    let p = calibration_path(root, &id)?;
    if p.exists() {
        if fs::read(p).map_err(|e| e.to_string())? != bytes {
            return Err("calibration revision changed on disk".into());
        }
    } else {
        storage::write_bytes(&p, &bytes).map_err(|e| e.to_string())?;
    }
    Ok(id)
}

pub(super) fn read_calibration<T: DeserializeOwned>(root: &Path, id: &str) -> Result<T, String> {
    let bytes = fs::read(calibration_path(root, id)?).map_err(|e| e.to_string())?;
    if format!("{:016x}", fnv1a_64(&bytes)) != id {
        return Err("changed calibration record".into());
    }
    serde_json::from_slice(&bytes).map_err(|e| e.to_string())
}

#[cfg(all(test, unix))]
#[test]
fn transaction_releases_lock_even_if_another_descriptor_survives() {
    let tmp = storage::ScratchDir::new(&std::env::temp_dir()).unwrap();
    let writer = lock(tmp.path()).unwrap();
    let duplicate = writer.0.try_clone().unwrap();
    assert!(lock(tmp.path()).is_err());
    drop(writer);
    let _next = lock(tmp.path()).unwrap();
    drop(duplicate);
}
