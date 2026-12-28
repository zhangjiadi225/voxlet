//! Inactive publications may replace their payloads with a *single* delta
//! against the immutable initial cast. No chains, no pruning of restore points.
use super::{delta::Delta, files, storage, Archive, BTreeSet, History, Scene};
use serde_json::{json, Value};
use std::{fs, path::Path};

const DELTA: &str = "world.delta.json";

impl History {
    fn initial(&self, root: &Path) -> Result<Archive, String> {
        let base = Scene::read_archive(root)?;
        if base.manifest.id != self.revisions[0] {
            return Err("initial world revision mismatch".into());
        }
        base.decode()?;
        Ok(base)
    }

    pub(super) fn read_revision(&self, root: &Path, id: &str) -> Result<Archive, String> {
        let path = self.path(root, id)?;
        // Readers prefer complete files. During an interrupted compaction or
        // restore, the verified delta is present until BOTH files are visible.
        let archive = Scene::read_archive(&path);
        if archive.is_ok()
            || id == self.revisions[0]
            || id == self.active()
            || self.drafts.contains(id)
        {
            return archive;
        }
        let delta = files::path(&path, DELTA)?;
        if !delta.try_exists().map_err(|e| e.to_string())? {
            return archive;
        }
        let delta: Delta = files::read(&delta)?;
        let recovered = delta.reconstruct(&self.initial(root)?, &path, id)?;
        for (name, bytes) in [
            ("scene.vxc", &recovered.bytes),
            ("locations.json", &recovered.maps),
        ] {
            let file = files::path(&path, name)?;
            if file.try_exists().map_err(|e| e.to_string())?
                && fs::read(file).map_err(|e| e.to_string())? != *bytes
            {
                return Err("conflicting partial world archive".into());
            }
        }
        Ok(recovered)
    }

    pub(super) fn materialize(&self, root: &Path, id: &str) -> Result<(), String> {
        let archive = self.archive(root, id)?;
        archive.decode()?;
        let path = self.path(root, id)?;
        let delta = files::path(&path, DELTA)?;
        if id == self.revisions[0] || !delta.try_exists().map_err(|e| e.to_string())? {
            return Ok(());
        }
        // Only remove a sidecar that really belongs to the verified revision.
        let restored =
            files::read::<Delta>(&delta)?.reconstruct(&self.initial(root)?, &path, id)?;
        if restored.bytes != archive.bytes || restored.maps != archive.maps {
            return Err("conflicting world delta".into());
        }
        for (name, bytes) in [
            ("scene.vxc", &archive.bytes),
            ("locations.json", &archive.maps),
        ] {
            let file = files::path(&path, name)?;
            if !file.try_exists().map_err(|e| e.to_string())? {
                storage::write_bytes(&file, bytes).map_err(|e| e.to_string())?;
            }
        }
        fs::remove_file(delta).map_err(|e| e.to_string())
    }

    pub(super) fn compact(&self, root: &Path) -> Result<Value, String> {
        let initial = self.initial(root)?;
        let mut saved = 0;
        let mut packed = Vec::new();
        for id in self.revisions.iter().collect::<BTreeSet<_>>() {
            if *id == initial.manifest.id || id == self.active() || self.drafts.contains(id) {
                continue;
            }
            let path = self.path(root, id)?;
            if files::path(&path, "world.json")?
                .try_exists()
                .map_err(|e| e.to_string())?
            {
                continue;
            }
            let vxc = files::path(&path, "scene.vxc")?;
            let maps = files::path(&path, "locations.json")?;
            if !vxc.try_exists().map_err(|e| e.to_string())?
                && !maps.try_exists().map_err(|e| e.to_string())?
            {
                continue;
            }
            let archive = self.archive(root, id)?;
            archive.decode()?;
            let output = files::path(&path, DELTA)?;
            let mut removed = 0;
            if !output.try_exists().map_err(|e| e.to_string())? {
                let data = serde_json::to_vec(&Delta::between(&initial, &archive))
                    .map_err(|e| e.to_string())?;
                if data.len() >= archive.bytes.len() + archive.maps.len() {
                    continue;
                }
                storage::write_bytes(&output, &data).map_err(|e| e.to_string())?;
                removed = data.len();
            }
            // Re-read and compare the exact persisted bytes before dropping
            // either payload. A failed verification keeps the originals.
            let check = files::read::<Delta>(&output)?.reconstruct(&initial, &path, id)?;
            if check.bytes != archive.bytes || check.maps != archive.maps {
                return Err("conflicting world delta".into());
            }
            let mut bytes = 0;
            for (file, len) in [(vxc, archive.bytes.len()), (maps, archive.maps.len())] {
                if file.try_exists().map_err(|e| e.to_string())? {
                    fs::remove_file(file).map_err(|e| e.to_string())?;
                    bytes += len;
                }
            }
            saved += bytes.saturating_sub(removed);
            packed.push(id);
        }
        Ok(json!({"packed":packed,"bytes_saved":saved}))
    }
}
