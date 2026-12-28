//! Read-only facts derived from decoded rig records. No additional wire fields.
use crate::{ActorBehavior, LoopMode, RigTemplate, SceneActorSpec, VoxletWorldBundle};
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Debug, Serialize)]
pub struct ClipInfo<'a> {
    pub id: &'a str,
    pub duration_ms: u32,
    pub mode: LoopMode,
    pub keyframes: usize,
    pub tracks: Vec<&'a str>,
}

#[derive(Debug, Serialize)]
pub struct SocketInfo<'a> {
    pub id: &'a str,
    pub label: &'a str,
    pub bone_id: &'a str,
    pub category: &'a str,
    pub default_part_id: Option<&'a str>,
    pub options: Vec<&'a str>,
}

#[derive(Debug, Serialize)]
pub struct RigInfo<'a> {
    pub bones: Vec<&'a str>,
    pub clips: Vec<ClipInfo<'a>>,
    pub sockets: Vec<SocketInfo<'a>>,
}

impl RigTemplate {
    pub fn inventory(&self) -> RigInfo<'_> {
        RigInfo {
            bones: self.bones.iter().map(|b| b.id.as_str()).collect(),
            clips: self
                .clips
                .iter()
                .map(|c| ClipInfo {
                    id: &c.id,
                    duration_ms: c.duration_ms,
                    mode: c.mode,
                    keyframes: c
                        .tracks
                        .iter()
                        .map(|t| t.keyframes.len())
                        .max()
                        .unwrap_or(0),
                    tracks: c.tracks.iter().map(|t| t.bone_id.as_str()).collect(),
                })
                .collect(),
            sockets: self
                .sockets
                .iter()
                .map(|s| SocketInfo {
                    id: &s.id,
                    label: &s.label,
                    bone_id: &s.bone_id,
                    category: &s.category,
                    default_part_id: s.default_part_id.as_deref(),
                    options: s.allowed_parts.iter().map(|o| o.id.as_str()).collect(),
                })
                .collect(),
        }
    }
}

impl VoxletWorldBundle {
    pub fn rig_inventory(&self) -> BTreeMap<&str, RigInfo<'_>> {
        self.rigs
            .iter()
            .map(|rig| (rig.id.as_str(), rig.inventory()))
            .collect()
    }
}

impl crate::VxcCoreArchive<'_> {
    /// Flat report in rig order. Read only motion chunks, never decode a movie or point cloud
    /// to discover its clip IDs. Runtime resolution must still match the owning rig.
    pub fn clip_ids(&self) -> Result<Vec<String>, crate::FormatError> {
        let mut ids = Vec::new();
        for (rig, count) in self
            .decode_manifest()?
            .rig_clip_counts
            .into_iter()
            .enumerate()
        {
            for clip in 0..count {
                ids.push(self.decode_rig_clip(rig as u32, clip)?.id);
            }
        }
        Ok(ids)
    }
}

impl SceneActorSpec {
    /// Requested at load time. This is not an observation of live playback.
    pub fn initial_clip_id(&self) -> &str {
        match &self.behavior {
            ActorBehavior::Stationary { clip_id, .. } | ActorBehavior::Synced { clip_id, .. } => {
                clip_id
            }
            ActorBehavior::SplinePatrol { walk_clip_id, .. } => walk_clip_id,
            ActorBehavior::FormationFollow { active_clip_id, .. } => active_clip_id,
        }
    }
}
