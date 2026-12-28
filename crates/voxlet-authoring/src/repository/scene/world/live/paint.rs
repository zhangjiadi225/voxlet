//! Stable source addresses are translated using the mounted archive's map.
//! Word offsets are never accepted from an agent or used as source identity.
use super::{files, LiveWorld, PreparedStroke};
use crate::{
    guard::Mutation,
    repository::{Command, Index, Request},
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{collections::BTreeSet, path::Path};
use voxlet_compiler::{
    entity::{Change, Edit, Lock, SourceMap},
    pipelines::surface::{Effect, Material, Region, Stroke},
};

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorldPaint {
    pub asset: String,
    pub part: String,
    pub patch: String,
    pub id: String,
    pub point_ids: BTreeSet<String>,
    pub material: Material,
}

pub(super) fn strokes<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<WorldPaint>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Input {
        One(WorldPaint),
        Many(Vec<WorldPaint>),
    }
    match Input::deserialize(d)? {
        Input::One(stroke) => Ok(vec![stroke]),
        Input::Many(strokes) if strokes.is_empty() => {
            Err(serde::de::Error::custom("paint needs at least one stroke"))
        }
        Input::Many(strokes) => Ok(strokes),
    }
}

impl WorldPaint {
    /// Match SurfelAsset::pack_point without re-quantizing position or normal.
    pub fn paint(&self, mut point: [u32; 4]) -> [u32; 4] {
        let m = self.material;
        let q = |v: f32| (v * 255.).round() as u8;
        point[2] = u32::from_le_bytes([m.rgb[0], m.rgb[1], m.rgb[2], q(m.metallic)]);
        point[3] = (point[3] & 0xffff) | u32::from_le_bytes([0, 0, q(m.roughness), q(m.emissive)]);
        point
    }

    pub(super) fn edit(&self) -> Edit {
        Edit {
            part: self.part.clone(),
            change: Change::Draw {
                patch: self.patch.clone(),
                stroke: Stroke {
                    id: self.id.clone(),
                    region: Region::Points {
                        ids: self.point_ids.clone(),
                    },
                    effect: Effect::Paint {
                        material: self.material,
                    },
                },
            },
        }
    }
}

impl LiveWorld {
    pub(super) fn prepare_paint(&self, stroke: WorldPaint) -> Result<PreparedStroke, String> {
        stroke.material.validate()?;
        if stroke.point_ids.is_empty()
            || stroke.id.trim().is_empty()
            || matches!(stroke.id.as_str(), "." | "..")
            || stroke.id.contains(['/', '\\', ':', '\0'])
        {
            return Err("paint requires a valid stroke id and explicit point_ids".into());
        }
        let archive = &self.mounted().archive;
        let stage = &archive.manifest.stage;
        let source = stage
            .sources
            .get(&stroke.asset)
            .ok_or("unknown paint asset")?;
        let part = source.parts.get(&stroke.part).ok_or("unknown paint part")?;
        if part.locked.contains(&Lock::Color) {
            return Err(format!("{}: Color is locked", stroke.part));
        }
        if stage.fittings.keys().any(|id| {
            stage
                .cast
                .actors
                .get(id)
                .is_some_and(|a| a.asset == stroke.asset)
        }) {
            return Err("paint a fitted asset through an entity trial and scene preview".into());
        }
        let maps = self
            .0
            .maps
            .get_or_init(|| serde_json::from_slice(&archive.maps).map_err(|e| e.to_string()))
            .as_ref()
            .map_err(Clone::clone)?;
        let Some(SourceMap::Surface { parts }) = maps.get(&stroke.asset) else {
            return Err("paint requires a particle asset".into());
        };
        let map = parts.get(&stroke.part).ok_or("missing part map")?;
        let id = map.surfel_id.as_deref().ok_or("no visible surface")?;
        let &(surface, len) = self.0.surfaces.get(id).ok_or("surface is not resident")?;
        if map.points.len() != len {
            return Err("surface map mismatch".into());
        }
        let mut points = Vec::with_capacity(stroke.point_ids.len());
        for (i, address) in map.points.iter().enumerate() {
            if map.patches.get(address.patch as usize) == Some(&stroke.patch)
                && map
                    .point_id(address)
                    .is_some_and(|name| stroke.point_ids.contains(name))
            {
                points.push(i);
            }
        }
        if points.len() != stroke.point_ids.len() {
            return Err("unknown or hidden point in named patch".into());
        }
        Ok(PreparedStroke {
            stroke,
            surface,
            points,
        })
    }

    pub(super) fn stage_paint(
        &self,
        library: &Path,
        scene: &str,
        paint: &[&WorldPaint],
        operation_id: &str,
    ) -> Result<Value, String> {
        let alias = &paint[0].asset;
        if paint.iter().any(|p| p.asset != *alias) {
            return Err("stage a single asset at a time".into());
        }
        let stage = &self.mounted().archive.manifest.stage;
        let source = stage.sources.get(alias).ok_or("unknown paint asset")?;
        let mut reference = stage
            .cast
            .assets
            .get(alias)
            .ok_or("unknown source pin")?
            .clone();
        let path = files::path(library, &reference.directory)?;
        let index = Index::open(&path)?;
        let active = index.current(&path)?;
        if reference.revision.as_deref() != Some(&source.revision)
            || active.report.revision != source.revision
            || active.report.artifacts.get(&reference.rep) != Some(&source.artifact)
            || active.calibration_revision != source.calibration_revision
        {
            return Err("entity pin or calibration changed, refresh before staging".into());
        }
        let command = Command {
            operation_id: operation_id.into(),
            base_revision: source.revision.clone(),
            request: Request::Trial {
                changes: vec![Mutation {
                    rep: reference.rep.clone(),
                    ops: paint.iter().map(|p| p.edit()).collect(),
                }],
                add_goals: None,
            },
        };
        let entry = Index::apply(&path, &command)?;
        reference.revision = Some(entry.candidate_revision.clone());
        Ok(
            json!({"kind":"entity_trial","directory":reference.directory,"operation_id":operation_id,"entry":entry,
            "after_entity_accept":{"mode":"world_trial","scene":scene,"base_revision":self.mounted().revision(),
                "assets":{(alias):reference}}}),
        )
    }
}
