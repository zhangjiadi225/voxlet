use super::Review;
use crate::guard::Report;
use serde::{de::DeserializeOwned, Serialize};
use std::{
    fs::{self, File},
    path::{Path, PathBuf},
};
use voxlet_compiler::media::storage;
use voxlet_format::fnv1a_64;

pub(super) fn digest(data: &impl Serialize) -> Result<String, String> {
    let bytes = serde_json::to_vec(data).map_err(|e| e.to_string())?;
    Ok(format!("{:016x}", fnv1a_64(&bytes)))
}
pub(super) fn path(root: &Path, relative: &str) -> Result<PathBuf, String> {
    storage::local_path(root, relative).map_err(|e| e.to_string())
}
pub(super) fn index_path(root: &Path) -> Result<PathBuf, String> {
    path(root, "entity-build.json")
}
pub(super) fn read<T: DeserializeOwned>(file: &Path) -> Result<T, String> {
    storage::read_json(file).map_err(|e| e.to_string())
}

pub(super) fn lock(root: &Path) -> Result<File, String> {
    fs::create_dir_all(root).map_err(|e| e.to_string())?;
    let f = File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(path(root, ".authoring.lock")?)
        .map_err(|e| e.to_string())?;
    f.try_lock()
        .map_err(|e| format!("cannot acquire entity write lock: {e}"))?;
    Ok(f)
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
        storage::write_json(&p, item).map_err(|e| e.to_string())?;
    }
    Ok(id)
}

pub(super) fn record<T: DeserializeOwned>(root: &Path, id: &str) -> Result<T, String> {
    let bytes = fs::read(record_path(root, id)?).map_err(|e| e.to_string())?;
    if format!("{:016x}", fnv1a_64(&bytes)) != id {
        return Err("changed revision record".into());
    }
    serde_json::from_slice(&bytes).map_err(|e| e.to_string())
}

impl Review {
    pub(super) fn verify(&self, root: &Path, report: &Report) -> Result<(), String> {
        if self.reviewer.trim().is_empty() || self.images.keys().ne(report.artifacts.keys()) {
            return Err("need a reviewer and evidence for every representation".into());
        }
        for (rep, frames) in &self.images {
            if frames.is_empty() {
                return Err(format!("{rep}: missing image evidence"));
            }
            for img in frames {
                let file = path(root, &img.path)?;
                if img.artifact != report.artifacts[rep]
                    || !img.path.starts_with(&format!("reviews/{}/", img.artifact))
                {
                    return Err(format!("{rep}: image from another artifact"));
                }
                let bytes = fs::read(&file).map_err(|e| e.to_string())?;
                if !bytes.starts_with(b"\x89PNG\r\n\x1a\n")
                    || storage::load_rgba8(&file).is_err()
                    || img.image_id != format!("{:016x}", fnv1a_64(&bytes))
                {
                    return Err(format!("{rep}: missing or changed PNG"));
                }
            }
        }
        Ok(())
    }
}
