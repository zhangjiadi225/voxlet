//! All entity writers share the same lock, including non-versioned builds.
use super::EntityBuildReport;
use crate::media::storage;
use std::fs::{self, File};
use std::path::{Path, PathBuf};

pub fn lock_entity_directory(root: &Path) -> Result<File, String> {
    fs::create_dir_all(root).map_err(|e| e.to_string())?;
    let path = storage::local_path(root, ".authoring.lock").map_err(|e| e.to_string())?;
    let file = File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(path)
        .map_err(|e| e.to_string())?;
    file.try_lock()
        .map_err(|e| format!("cannot acquire entity write lock: {e}"))?;
    Ok(file)
}

pub(super) struct BuildDirectory {
    _lock: File,
    index: PathBuf,
    pub previous: Option<EntityBuildReport>,
}

impl BuildDirectory {
    pub fn open(root: &Path) -> Result<Self, String> {
        let lock = lock_entity_directory(root)?;
        let index = storage::local_path(root, "entity-build.json").map_err(|e| e.to_string())?;
        let previous = if index.try_exists().map_err(|e| e.to_string())? {
            let data: serde_json::Value = storage::read_json(&index).map_err(|e| e.to_string())?;
            if data.get("repository").is_some() {
                return Err(
                    "versioned entity directory: use entity edit or a new output directory".into(),
                );
            }
            serde_json::from_value(data).ok()
        } else {
            None
        };
        Ok(Self {
            _lock: lock,
            index,
            previous,
        })
    }

    pub fn publish(self, report: &EntityBuildReport) -> Result<(), String> {
        storage::write_json(&self.index, report).map_err(|e| e.to_string())
    }
}
