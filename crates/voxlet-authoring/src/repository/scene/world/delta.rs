//! Byte deltas operate on the two opaque artifacts, leaving v6 and the scene
//! digest/acceptance checks as the only authorities on their contents.
use super::{files, Archive, History, Scene};
use crate::scene::{Cast, WorldRegion};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{collections::HashMap, path::Path, sync::Arc};
use voxlet_format::{VoxletLimits, VoxletWorldBundle};

/// Destination offset, source offset, byte count. All gaps are filled from
/// 'data', in order. There are no self-referential or recursive copies.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Patch {
    copies: Vec<[usize; 3]>,
    data: String,
}

impl Patch {
    fn between(old: &[u8], new: &[u8]) -> Self {
        if old == new {
            return Self {
                copies: if old.is_empty() {
                    vec![]
                } else {
                    vec![[0, 0, old.len()]]
                },
                data: String::new(),
            };
        }
        // An insertion can move every later compressed chunk. Seek a matching
        // anchor in the old payload and extend it in both directions.
        const ANCHOR: usize = 32;
        let anchors: HashMap<_, _> = old
            .windows(ANCHOR)
            .enumerate()
            .step_by(256)
            .map(|(i, key)| (key, i))
            .collect();
        let mut copies = Vec::new();
        let mut data = Vec::new();
        let mut end = 0;
        let mut i = 0;
        while i + ANCHOR <= new.len() {
            let key = &new[i..i + ANCHOR];
            // Prefer same-offset data. Otherwise a repetitive payload can
            // keep matching a short tail even when most bytes are unchanged.
            let mut source = if old.get(i..i + ANCHOR) == Some(key) {
                i
            } else if let Some(&index) = anchors.get(key) {
                index
            } else {
                i += 1;
                continue;
            };
            while i > end && source > 0 && old[source - 1] == new[i - 1] {
                source -= 1;
                i -= 1;
            }
            data.extend_from_slice(&new[end..i]);
            let mut len = ANCHOR;
            while i + len < new.len()
                && source + len < old.len()
                && old[source + len] == new[i + len]
            {
                len += 1;
            }
            copies.push([i, source, len]);
            i += len;
            end = i;
        }
        data.extend_from_slice(&new[end..]);
        Self {
            copies,
            data: STANDARD.encode(data),
        }
    }

    fn apply(&self, old: &[u8]) -> Result<Vec<u8>, String> {
        let limit = VoxletLimits::default().max_uncompressed_bytes;
        if self.data.len() > limit.div_ceil(3) * 4 {
            return Err("oversized world delta".into());
        }
        let data = STANDARD.decode(&self.data).map_err(|e| e.to_string())?;
        let mut rest = data.as_slice();
        let mut result = Vec::new();
        for &[dest, source, len] in &self.copies {
            let gap = dest
                .checked_sub(result.len())
                .ok_or("overlapping world delta copies")?;
            if len == 0
                || dest > limit
                || len > limit - dest
                || source > old.len()
                || len > old.len() - source
                || gap > rest.len()
            {
                return Err("invalid world delta range".into());
            }
            result.extend_from_slice(&rest[..gap]);
            rest = &rest[gap..];
            result.extend_from_slice(&old[source..source + len]);
        }
        if rest.len() > limit - result.len() {
            return Err("oversized world delta".into());
        }
        result.extend_from_slice(rest);
        Ok(result)
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Delta {
    base_scene_id: String,
    scene_id: String,
    vxc: Patch,
    maps: Patch,
}

impl Delta {
    pub(super) fn between(old: &Archive, new: &Archive) -> Self {
        Self {
            base_scene_id: old.manifest.id.clone(),
            scene_id: new.manifest.id.clone(),
            vxc: Patch::between(&old.bytes, &new.bytes),
            maps: Patch::between(&old.maps, &new.maps),
        }
    }

    pub(super) fn reconstruct(
        &self,
        base: &Archive,
        path: &Path,
        id: &str,
    ) -> Result<Archive, String> {
        if self.base_scene_id != base.manifest.id || self.scene_id != id {
            return Err("stale world delta".into());
        }
        let manifest: crate::scene::Manifest = files::read(&files::path(path, "cast.json")?)?;
        if manifest.id != id {
            return Err("world revision mismatch".into());
        }
        Ok(Archive {
            manifest,
            bytes: self.vxc.apply(&base.bytes)?,
            maps: self.maps.apply(&base.maps)?,
        })
    }
}

/// The mounted, verified compressed payload. A refresh needs only the new
/// published manifest and a delta against these bytes.
#[derive(Clone)]
pub struct MountedWorld {
    pub(super) archive: Arc<Archive>,
    revision: String,
}

impl MountedWorld {
    pub fn id(&self) -> &str {
        &self.archive.manifest.id
    }

    pub fn revision(&self) -> &str {
        &self.revision
    }

    /// Hold the same non-blocking writer lock as publication through the
    /// request boundary. A restore back to the same scene still changes the log.
    pub fn with_current<T>(
        &self,
        root: &Path,
        action: impl FnOnce() -> Result<T, String>,
    ) -> Result<T, String> {
        if !root.is_dir() {
            return Err("missing mounted directory".into());
        }
        let _guard = files::lock(root)?;
        let head = History::read(root)?;
        if head.active() != self.id() || crate::digest(&head.revisions)? != self.revision {
            return Err("stale mounted history, refresh before applying edits".into());
        }
        action()
    }

    pub fn open(
        root: &Path,
        previous: Option<&Self>,
        update: Option<&Value>,
        region: Option<&WorldRegion>,
    ) -> Result<(Self, Cast, VoxletWorldBundle), String> {
        let history = History::read(root)?;
        let id = history.active();
        let revision = crate::digest(&history.revisions)?;
        let archive = if let Some(value) = update {
            let mounted = previous.ok_or("world delta requires a mounted base_scene_id")?;
            let delta = Delta::deserialize(value).map_err(|e| e.to_string())?;
            Arc::new(delta.reconstruct(&mounted.archive, &history.path(root, id)?, id)?)
        } else if let (Some(previous), Some(region)) =
            (previous.filter(|old| old.id() == id), region)
        {
            let (cast, world) = region.refocus(&previous.archive)?;
            return Ok((
                Self {
                    archive: Arc::clone(&previous.archive),
                    revision,
                },
                cast,
                world,
            ));
        } else {
            Arc::new(history.archive(root, id)?)
        };
        let scene = archive.decode()?;
        let (cast, world) = match region {
            Some(region) => region.select(scene)?,
            None => (scene.stage.cast, scene.world),
        };
        Ok((Self { archive, revision }, cast, world))
    }
}

impl Scene {
    pub fn world_delta(root: &Path, base_scene_id: &str) -> Result<Value, String> {
        let history = History::read(root)?;
        if !history.revisions.iter().any(|id| id == base_scene_id) {
            return Err("unpublished world base scene".into());
        }
        let base = history.archive(root, base_scene_id)?;
        base.decode()?;
        let target = history.archive(root, history.active())?;
        target.decode()?;
        let delta = Delta::between(&base, &target);
        let delta_bytes = serde_json::to_vec(&delta).map_err(|e| e.to_string())?.len();
        Ok(json!({"delta":delta,"delta_bytes":delta_bytes,
            "full_bytes":target.bytes.len()+target.maps.len()}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shifted_literals_and_opaque_chunks_round_trip() {
        let old: Vec<_> = (0_u32..8192).flat_map(u32::to_le_bytes).collect();
        let mut new = old.clone();
        new.splice(37..182, [99, 88]);
        new.splice(2271..2271, [0; 64]);
        new.extend([89, 91, 200]);
        let patch = Patch::between(&old, &new);
        assert_eq!(patch.apply(&old).unwrap(), new);
        assert!(serde_json::to_vec(&patch).unwrap().len() < new.len() / 8);
        for next in [&old[..], &[], &[127; 9], &[0; 8192]] {
            assert_eq!(Patch::between(&old, next).apply(&old).unwrap(), next);
        }
    }

    #[test]
    fn repeated_payloads_stay_small_after_a_local_edit() {
        let old = [0; 1024 * 64];
        let mut new = old;
        new[131] = 1;
        let patch = Patch::between(&old, &new);
        assert_eq!(patch.apply(&old).unwrap(), new);
        assert_eq!(patch.copies.len(), 2);
    }

    #[test]
    fn malformed_ranges_are_rejected() {
        for copies in [
            vec![[0, 0, 4], [2, 1, 1]],
            vec![[0, 0, 0]],
            vec![[0, usize::MAX, 2]],
            vec![[1, 1, 1]],
            vec![[0, 0, usize::MAX]],
        ] {
            assert!(Patch {
                copies,
                data: String::new()
            }
            .apply(&[0; 10])
            .is_err());
        }
    }
}
