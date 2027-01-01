//! Typed, copy-on-write edits. All target IDs are relative to a validated source revision.
mod cells;
mod drawing;
mod topology;
pub use cells::SourceDrawing;
pub use drawing::{DrawingChange, DrawingEdit};

use super::{
    Action, Document, DriverInputSpec, DriverSpec, JointEdit, Lock, PoseKey, Representation,
    SourceMap, REST,
};
use crate::media::storage;
use crate::pipelines::sprite::parse_hex_rgba;
use crate::pipelines::sprite::parts::{Layer, LayerKey};
use crate::pipelines::surface::{
    Effect, JointBinding, Midpoint, OrientedPoint, Patch, Region, Shape, Stroke, SurfaceSplit, Tool,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use voxlet_format::VoxletLimits;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Edit {
    pub part: String,
    #[serde(flatten)]
    pub change: Change,
}

// A driver ID is document-wide. Both sides of a replacement must belong to
// the part whose motion lock was checked and to the selected representation.
fn check_driver_owner(driver: &DriverSpec, rep: &str, part: &str) -> Result<(), String> {
    if driver.target.part() != part || driver.rep.as_deref().is_some_and(|r| r != rep) {
        return Err(format!("driver does not belong to {rep}/{part}"));
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Change {
    /// Replace or recolor one held drawing on a live layer.
    EditDrawing(DrawingEdit),
    /// Layer-local source cells on one drawing. Preserve each original alpha.
    PaintCells {
        action: String,
        beat: usize,
        cells: Vec<[u16; 2]>,
        rgb: [u8; 3],
    },
    /// Visible canvas coordinates. Only this action beat receives a new source frame.
    PaintPixel {
        action: String,
        beat: usize,
        canvas: [u16; 2],
        glyph: String,
        /// Optionally define a fresh palette key. Existing swatches are immutable.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        color: Option<String>,
    },
    /// Replace one swatch only on the visible samples of a particular layer.
    RecolorVisible {
        action: String,
        beat: usize,
        from: String,
        glyph: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        color: Option<String>,
    },
    /// Parent-local translation at a single action beat.
    ShiftLayer {
        action: String,
        beat: usize,
        delta_px: [f32; 2],
    },
    /// Assign a meaning to a local drawing, shift and visibility. Existing
    /// actions keep the concrete keys selected when they were created.
    NamePose {
        pose: String,
        key: LayerKey,
    },
    /// Add a joint track or a pixel layer sequence. Existing tracks and
    /// action clocks cannot be replaced implicitly.
    Animate {
        action: String,
        beats_ms: Vec<u32>,
        #[serde(default)]
        looped: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        angles_deg: Option<Vec<f32>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        track: Option<super::JointTrack>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        local: bool,
        /// Only a confirmed template transfer can opt in to replacing this channel.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        replace_digest: Option<String>,
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        param_tracks: BTreeMap<String, Vec<super::ParamKey>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        keys: Option<Vec<LayerKey>>,
    },
    /// Record provenance for a transferred action without referencing an external library.
    SetActionProvenance {
        action: String,
        provenance: super::ActionProvenance,
    },
    /// Upsert a declared rig parameter.
    UpsertParam {
        name: String,
        spec: super::ParamSpec,
    },
    /// Upsert a parameter or view-relative driver.
    UpsertDriver {
        driver_id: String,
        spec: super::DriverSpec,
    },
    /// Remove a declared driver by ID.
    RemoveDriver {
        driver_id: String,
    },
    /// Upsert a named sparse morph target on a surface representation.
    UpsertMorphTarget {
        name: String,
        spec: crate::pipelines::surface::MorphTargetSpec,
    },
    /// Remove a named sparse morph target.
    RemoveMorphTarget {
        name: String,
    },
    /// Set StepHold discrete visibility/material appearance track on a surface part.
    SetAppearanceTrack {
        action: String,
        track: super::AppearanceTrack,
    },
    /// Update the influence of this surface node's parent.
    Bind {
        binding: JointBinding,
    },
    /// Rebase a rigid particle joint without moving its resting artwork.
    SetJoint(JointEdit),
    /// Changes the shared action, so all representations are rebuilt.
    Angle {
        action: String,
        beat: usize,
        degrees: f32,
    },
    /// Shared hinge keys or a key local to this mutation's representation.
    InsertKey {
        action: String,
        #[serde(default)]
        local: bool,
        key: PoseKey,
    },
    UpdateKey {
        action: String,
        #[serde(default)]
        local: bool,
        key: PoseKey,
    },
    RemoveKey {
        action: String,
        #[serde(default)]
        local: bool,
        ms: u32,
    },
    AddPoint {
        patch: String,
        point_id: String,
        point: OrientedPoint,
    },
    /// Insert the observed rest midpoint of one supported edge between two raw points.
    RefineEdge {
        patch: String,
        point_id: String,
        parents: [String; 2],
    },
    /// Collapse one redundant raw point into a surviving neighbor.
    CollapseEdge {
        patch: String,
        keep: String,
        remove: String,
    },
    /// Insert the observed rest midpoint of a supported gap between opposed parents and witnesses.
    RepairGap {
        patch: String,
        point_id: String,
        parents: [String; 2],
        witnesses: [String; 2],
    },
    /// Replace a named raw sample. Ordered paint and visibility strokes still apply.
    UpdatePoint {
        patch: String,
        point_id: String,
        point: OrientedPoint,
    },
    RemovePoint {
        patch: String,
        point_id: String,
    },
    Sculpt {
        patch: String,
        seed: String,
        radius: f32,
        tool: Tool,
    },
    /// Extract named points or a connected neighborhood and complete the exposed surface.
    Split(SurfaceSplit),
    /// Set the base color of an entire patch, preserving metallic, emission
    /// and explicit paint strokes. Roughness changes only when supplied.
    RecolorPatch {
        patch: String,
        rgb: [u8; 3],
        #[serde(default, skip_serializing_if = "Option::is_none")]
        roughness: Option<f32>,
    },
    MovePatch {
        patch: String,
        delta: [f32; 3],
    },
    Draw {
        patch: String,
        stroke: Stroke,
    },
    AddPatch {
        patch: String,
        source: Patch,
    },
    RemovePatch {
        patch: String,
    },
    Resample {
        patch: String,
        spacing: f32,
    },
}

impl Change {
    pub(crate) fn track_action(&self) -> Option<&str> {
        match self {
            Self::Angle { action, .. }
            | Self::Animate { action, .. }
            | Self::InsertKey { action, .. }
            | Self::UpdateKey { action, .. }
            | Self::RemoveKey { action, .. } => Some(action),
            Self::SetActionProvenance { .. }
            | Self::UpsertParam { .. }
            | Self::UpsertDriver { .. }
            | Self::RemoveDriver { .. }
            | Self::UpsertMorphTarget { .. }
            | Self::RemoveMorphTarget { .. }
            | Self::SetAppearanceTrack { .. } => None,
            _ => None,
        }
    }

    pub fn field(&self) -> Lock {
        match self {
            Self::EditDrawing(_)
            | Self::RecolorPatch { .. }
            | Self::PaintCells { .. }
            | Self::PaintPixel { .. }
            | Self::RecolorVisible { .. }
            | Self::Draw {
                stroke:
                    Stroke {
                        effect: Effect::Paint { .. },
                        ..
                    },
                ..
            } => Lock::Color,
            Self::NamePose { .. }
            | Self::Bind { .. }
            | Self::SetJoint(_)
            | Self::Angle { .. }
            | Self::InsertKey { .. }
            | Self::UpdateKey { .. }
            | Self::RemoveKey { .. }
            | Self::ShiftLayer { .. }
            | Self::Animate { .. }
            | Self::SetActionProvenance { .. }
            | Self::UpsertParam { .. }
            | Self::UpsertDriver { .. }
            | Self::RemoveDriver { .. }
            | Self::SetAppearanceTrack { .. } => Lock::Motion,
            Self::UpsertMorphTarget { .. } | Self::RemoveMorphTarget { .. } => Lock::Shape,
            _ => Lock::Shape,
        }
    }
}

// None invalidates a patch. Some(id) only invalidates the original point
// with that name, e.g. after a partial split followed by an insertion.
type Replaced<'a> = BTreeSet<(&'a str, &'a str, &'a str, Option<&'a str>)>;

impl Edit {
    fn selection_source<'a>(
        &self,
        doc: &'a Document,
        key: &str,
        patch: &str,
    ) -> Result<&'a Patch, String> {
        let Some(Representation::Surface(model)) = doc.representations.get(key) else {
            return Err("selection requires a particle representation".into());
        };
        model
            .nodes
            .get(&self.part)
            .and_then(|node| node.patches.get(patch))
            .ok_or_else(|| "missing selection source".into())
    }

    /// Expand the immutable source ranges before applying the ordinary split
    /// or stroke. A saved document never depends on the camera or an ID cache.
    fn freeze(
        &self,
        doc: &Document,
        current: &Document,
        key: &str,
        revision: &mut Option<String>,
        replaced: &Replaced<'_>,
    ) -> Result<Option<Self>, String> {
        let (patch, selection) = match &self.change {
            Change::Split(split) => {
                let Some(selection) = &split.selection else {
                    return Ok(None);
                };
                if split.ids.is_some() || split.seed.is_some() {
                    return Err("selection cannot be combined with ids or seed".into());
                }
                (&split.patch, selection)
            }
            Change::Draw {
                patch,
                stroke:
                    Stroke {
                        region: Region::Selection { selection },
                        ..
                    },
            } => (patch, selection),
            _ => return Ok(None),
        };
        if selection.rep != key || selection.part != self.part || &selection.patch != patch {
            return Err("selection belongs to a different representation, part or patch".into());
        }
        if revision.is_none() {
            *revision = Some(doc.revision()?);
        }
        if revision.as_ref() != Some(&selection.revision) {
            return Err("stale selection revision, probe the current source again".into());
        }
        let replaced_at =
            |id: Option<&str>| replaced.contains(&(key, self.part.as_str(), patch.as_str(), id));
        if replaced_at(None) {
            return Err("selection source was replaced in this edit".into());
        }
        let ids = selection.resolve(self.selection_source(doc, key, patch)?)?;
        // Check ownership at this step. A later addition could otherwise
        // make a stroke targeting a point already split away look valid.
        let Shape::Points { points } = &self.selection_source(current, key, patch)?.shape else {
            return Err("selection requires named source particles".into());
        };
        if ids
            .iter()
            .any(|id| !points.contains_key(id) || replaced_at(Some(id.as_str())))
        {
            return Err("selection point was moved or replaced in this edit".into());
        }
        let mut edit = self.clone();
        match &mut edit.change {
            Change::Split(split) => {
                split.selection = None;
                split.ids = Some(ids);
            }
            Change::Draw { stroke, .. } => stroke.region = Region::Points { ids },
            _ => unreachable!(),
        }
        Ok(Some(edit))
    }
}

impl Document {
    /// A batch is private until all affected representations compile. Apply
    /// the typed operations to one copy in order so later picks see earlier edits.
    pub(super) fn apply_batch<'a>(
        &self,
        groups: impl IntoIterator<Item = (&'a str, &'a [Edit])>,
        verified_revision: Option<&str>,
        mut observe: impl FnMut(usize, Midpoint<'_>) -> Result<(), String>,
    ) -> Result<Self, String> {
        self.validate()?;
        let mut next = self.clone();
        let mut revision = verified_revision.map(str::to_owned);
        let mut replaced = Replaced::new();
        let mut topology = topology::TopologyGuard::default();
        let mut ordinal = 0;
        for (key, ops) in groups {
            if ops.is_empty() {
                return Err("empty edit".into());
            }
            // Recoloring a beat only replaces its own drawing. Distinct beats
            // can share one projection. A loop's two seam keys, a rest edit or
            // another operation can affect a later pick, so evaluate in order.
            let mut beats = BTreeSet::new();
            let independent = ops.len() > 1
                && ops.iter().all(|op| {
                    let Change::RecolorVisible { action, beat, .. } = &op.change else {
                        return false;
                    };
                    next.actions
                        .get(action)
                        .is_some_and(|clip| beats.insert((action, clip.sampled_beat(*beat))))
                });
            let colors = independent
                .then(|| next.compile(key).map(|p| p.locations))
                .transpose()?;
            for op in ops {
                if let Change::Animate {
                    action,
                    replace_digest: Some(expected),
                    ..
                } = &op.change
                {
                    let stored = self
                        .action_provenance
                        .get(action)
                        .and_then(|p| p.channel_digests.get(&op.part));
                    if stored != Some(expected)
                        || self.transferred_channel_digest(action, &op.part)? != *expected
                    {
                        return Err(format!(
                            "{action}/{}: stale or locally edited transfer",
                            op.part
                        ));
                    }
                }
                if let Change::UpsertMorphTarget { spec, .. } = &op.change {
                    if revision.is_none() {
                        revision = Some(self.revision()?);
                    }
                    if revision.as_deref() != Some(spec.base_geometry_revision.as_str()) {
                        return Err(
                            "stale morph base_geometry_revision, select points again".into()
                        );
                    }
                }
                let frozen = op.freeze(self, &next, key, &mut revision, &replaced)?;
                next.apply(
                    key,
                    frozen.as_ref().unwrap_or(op),
                    colors.as_ref(),
                    &mut topology,
                    &mut |mid| observe(ordinal, mid),
                )?;
                ordinal += 1;
                // An ID removed and then recreated in this batch has a new identity.
                let (patch, point) = match &op.change {
                    Change::AddPoint {
                        patch, point_id, ..
                    }
                    | Change::RefineEdge {
                        patch, point_id, ..
                    }
                    | Change::RepairGap {
                        patch, point_id, ..
                    }
                    | Change::RemovePoint { patch, point_id } => (patch, Some(point_id.as_str())),
                    Change::CollapseEdge { patch, remove, .. } => (patch, Some(remove.as_str())),
                    Change::RemovePatch { patch }
                    | Change::AddPatch { patch, .. }
                    | Change::Sculpt {
                        patch,
                        tool: Tool::Refine { .. },
                        ..
                    } => (patch, None),
                    // A full split also removes its source. A subsequent split
                    // might reuse that name for a freshly inferred backing.
                    Change::Split(split)
                        if matches!(
                            &next.representations[key], Representation::Surface(model)
                            if !model.nodes[&op.part].patches.contains_key(&split.patch)
                        ) =>
                    {
                        (&split.patch, None)
                    }
                    _ => continue,
                };
                replaced.insert((key, op.part.as_str(), patch.as_str(), point));
            }
            topology.clear();
            next.validate()?;
            next.check_link_locks(key, ops)?;
        }
        Ok(next)
    }

    pub fn edited(&self, key: &str, ops: &[Edit]) -> Result<Self, String> {
        let next = self.apply_batch([(key, ops)], None, |_, _| Ok(()))?;
        // Validate the complete candidate before it can escape, including all
        // representations touched by a shared track.
        if ops.iter().any(|op| op.change.track_action().is_some()) {
            for name in next.representations.keys() {
                next.compile(name)?;
            }
        } else {
            next.compile(key)?;
        }
        if next.revision()? == self.revision()? {
            return Err("edit made no change".into());
        }
        Ok(next)
    }

    // Parameters and their action tracks are shared by every consuming driver.
    pub(super) fn check_param_motion(&self, name: &str, rep: Option<&str>) -> Result<(), String> {
        for driver in self.drivers.values() {
            if matches!((rep, driver.rep.as_deref()), (Some(a), Some(b)) if a != b) {
                continue;
            }
            if matches!(&driver.input, DriverInputSpec::Param { param } if param == name) {
                let part = driver.target.part();
                if self
                    .parts
                    .get(part)
                    .is_some_and(|p| p.locked.contains(&Lock::Motion))
                {
                    return Err(format!("{part}: motion driven by '{name}' is locked"));
                }
            }
        }
        Ok(())
    }

    fn apply(
        &mut self,
        key: &str,
        edit: &Edit,
        colors: Option<&SourceMap>,
        topology: &mut topology::TopologyGuard,
        observe: &mut dyn FnMut(Midpoint<'_>) -> Result<(), String>,
    ) -> Result<(), String> {
        if !matches!(
            edit.change,
            Change::RepairGap { .. } | Change::CollapseEdge { .. }
        ) {
            topology.clear();
        }
        let part = &edit.part;
        let locks = &self
            .parts
            .get(part)
            .ok_or_else(|| format!("unknown part {part}"))?
            .locked;
        let field = edit.change.field();
        if locks.contains(&field) {
            return Err(format!("{part}: {field:?} is locked"));
        }
        if locks.contains(&Lock::Color)
            && matches!(
                edit.change,
                Change::AddPatch { .. }
                    | Change::RemovePatch { .. }
                    | Change::AddPoint { .. }
                    | Change::RefineEdge { .. }
                    | Change::CollapseEdge { .. }
                    | Change::RepairGap { .. }
                    | Change::UpdatePoint { .. }
                    | Change::RemovePoint { .. }
            )
        {
            return Err(format!("{part}: cannot replace a color-locked patch"));
        }
        let Some(rep) = self.representations.get(key) else {
            return Err(format!("unknown representation {key}"));
        };
        match &edit.change {
            Change::InsertKey { .. } | Change::UpdateKey { .. } | Change::RemoveKey { .. } => {
                self.edit_track(key, part, &edit.change)?;
            }
            Change::SetJoint(joint) => joint.apply(self, key, part)?,
            Change::Split(split) => {
                if !locks.is_empty() {
                    return Err(format!(
                        "{part}: splitting requires unlocked color, shape and motion"
                    ));
                }
                if self.representations.len() != 1 {
                    return Err("split needs a single surface representation, other views have no confirmed point correspondence".into());
                }
                if self.parts.contains_key(&split.new_part) {
                    return Err(format!("part already exists: {}", split.new_part));
                }
                let Some(Representation::Surface(model)) = self.representations.get_mut(key) else {
                    return Err("expected surface".into());
                };
                model.split(part, split)?;
                self.parts.insert(
                    split.new_part.clone(),
                    super::Part::layer("target", Some(part.clone())),
                );
            }
            Change::NamePose {
                pose,
                key: pose_key,
            } => {
                let layer = self.pixel_layer(key, part)?;
                layer.poses.insert(pose.clone(), *pose_key);
            }
            Change::SetActionProvenance { action, provenance } => {
                if !self.actions.contains_key(action) {
                    return Err(format!("{action}: missing action for provenance"));
                }
                if provenance.binding.is_empty()
                    || !provenance.binding.values().any(|p| p == part)
                    || provenance.binding.values().collect::<BTreeSet<_>>().len()
                        != provenance.binding.len()
                    || provenance.binding.values().any(|p| {
                        !self.parts.contains_key(p)
                            || self.parts[p].locked.contains(&Lock::Motion)
                            || provenance.channel_digests.get(p)
                                != self.transferred_channel_digest(action, p).ok().as_ref()
                    })
                {
                    return Err(format!(
                        "{action}: invalid or stale transferred channel provenance"
                    ));
                }
                self.action_provenance
                    .insert(action.clone(), provenance.clone());
            }
            Change::UpsertParam { name, spec } => {
                if self.params.get(name) != Some(spec) {
                    self.check_param_motion(name, None)?;
                }
                self.params.insert(name.clone(), spec.clone());
            }
            Change::UpsertDriver { driver_id, spec } => {
                check_driver_owner(spec, key, part)?;
                if let Some(old) = self.drivers.get(driver_id) {
                    check_driver_owner(old, key, part)?;
                    if old.rep != spec.rep {
                        return Err(format!(
                            "driver '{driver_id}' cannot change representation scope"
                        ));
                    }
                }
                self.drivers.insert(driver_id.clone(), spec.clone());
            }
            Change::RemoveDriver { driver_id } => {
                let old = self
                    .drivers
                    .get(driver_id)
                    .ok_or_else(|| format!("unknown driver '{driver_id}'"))?;
                check_driver_owner(old, key, part)?;
                self.drivers.remove(driver_id);
            }
            Change::UpsertMorphTarget { name, spec } => {
                let Some(Representation::Surface(model)) = self.representations.get_mut(key) else {
                    return Err("morph targets require a surface representation".into());
                };
                if spec.part != *part {
                    return Err(format!(
                        "morph target '{name}' part '{}' does not match edit target '{part}'",
                        spec.part
                    ));
                }
                if model
                    .morph_targets
                    .get(name)
                    .is_some_and(|old| old.part != *part)
                {
                    return Err(format!("morph target '{name}' does not belong to '{part}'"));
                }
                spec.validate(model, name)?;
                model.morph_targets.insert(name.clone(), spec.clone());
            }
            Change::RemoveMorphTarget { name } => {
                let Some(Representation::Surface(model)) = self.representations.get_mut(key) else {
                    return Err("morph targets require a surface representation".into());
                };
                let old = model
                    .morph_targets
                    .get(name)
                    .ok_or_else(|| format!("unknown morph target '{name}'"))?;
                if old.part != *part {
                    return Err(format!("morph target '{name}' does not belong to '{part}'"));
                }
                model.morph_targets.remove(name);
            }
            Change::SetAppearanceTrack { action, track } => {
                let clip = self
                    .actions
                    .get_mut(action)
                    .ok_or_else(|| format!("{action}: missing action for appearance track"))?;
                clip.appearance_tracks
                    .entry(key.to_owned())
                    .or_default()
                    .insert(part.clone(), track.clone());
            }
            Change::Animate {
                action,
                beats_ms,
                looped,
                angles_deg,
                track,
                local,
                replace_digest,
                param_tracks,
                keys,
            } => {
                if angles_deg.is_none() && track.is_none() && keys.is_none() {
                    return Err(format!("{part}: supply angles_deg, track, or layer keys"));
                }
                if angles_deg.is_some() && track.is_some() {
                    return Err(format!(
                        "{action}/{part}: supply either angles_deg or independent track, not both"
                    ));
                }
                if *local && track.is_none() {
                    return Err(format!("{part}: local requires an independent track"));
                }
                for name in param_tracks.keys() {
                    self.check_param_motion(name, None)?;
                }
                let clip = self
                    .actions
                    .entry(action.clone())
                    .or_insert_with(|| Action {
                        beats_ms: beats_ms.clone(),
                        looped: *looped,
                        ..Action::default()
                    });
                if clip.beats_ms != *beats_ms || clip.looped != *looped {
                    return Err(format!("{action}: conflicting action clock"));
                }
                let replacing = replace_digest.is_some();
                if replacing && (angles_deg.is_some() || track.is_some()) {
                    clip.angles_deg.remove(part);
                    clip.tracks.remove(part);
                    if let Some(map) = clip.representation_tracks.get_mut(key) {
                        map.remove(part);
                    }
                    clip.representation_tracks
                        .retain(|_, tracks| !tracks.is_empty());
                }
                for (param, sequence) in param_tracks {
                    if !replacing && clip.param_tracks.contains_key(param) {
                        return Err(format!("{action}/{param}: parameter track already exists"));
                    }
                    clip.param_tracks.insert(param.clone(), sequence.clone());
                }
                if let Some(angles) = angles_deg {
                    if clip.angles_deg.contains_key(part) || clip.has_independent_track(part) {
                        return Err(format!("{action}/{part}: angle track already exists"));
                    }
                    clip.angles_deg.insert(part.clone(), angles.clone());
                }
                if let Some(independent) = track {
                    if clip.angles_deg.contains_key(part)
                        || clip.tracks.contains_key(part)
                        || clip
                            .representation_tracks
                            .iter()
                            .any(|(rep, map)| (!local || rep == key) && map.contains_key(part))
                    {
                        return Err(format!("{action}/{part}: track already exists"));
                    }
                    match independent {
                        super::JointTrack::Angle { .. } if !*local => {
                            clip.tracks.insert(part.clone(), independent.clone());
                        }
                        _ => {
                            clip.representation_tracks
                                .entry(key.to_owned())
                                .or_default()
                                .insert(part.clone(), independent.clone());
                        }
                    }
                }
                if let Some(keys) = keys {
                    let layer = self.pixel_layer(key, part)?;
                    if !replacing && layer.keys.contains_key(action) {
                        return Err(format!("{action}/{part}: layer track already exists"));
                    }
                    layer.keys.insert(action.clone(), keys.clone());
                }
            }
            Change::Angle {
                action,
                beat,
                degrees,
            } => {
                let clip = self.actions.get_mut(action).ok_or("missing action")?;
                if clip.has_independent_track(part) {
                    return Err(format!(
                        "{action}/{part}: use update_key or insert_key in milliseconds"
                    ));
                }
                let peer = clip.seam_peer(*beat);
                let track = clip
                    .angles_deg
                    .get_mut(part)
                    .ok_or_else(|| format!("missing angle track for {action}/{part}"))?;
                if let Some(peer) = peer {
                    let delta = degrees - track.get(*beat).ok_or("unknown beat")?;
                    *track.get_mut(peer).ok_or("missing loop endpoint")? += delta;
                }
                *track.get_mut(*beat).ok_or("unknown beat")? = *degrees;
            }
            Change::EditDrawing(change) => change.apply(self, key, part)?,
            Change::PaintCells {
                action,
                beat,
                cells,
                rgb,
            } => {
                self.paint_cells(key, part, action, *beat, cells, *rgb)?;
            }
            Change::PaintPixel {
                action,
                beat,
                glyph,
                color,
                ..
            }
            | Change::RecolorVisible {
                action,
                beat,
                glyph,
                color,
                ..
            } => {
                let Representation::Pixels(art) = rep else {
                    return Err("expected pixel art".into());
                };
                if art.live.is_some() {
                    return Err("palette edits require a baked pixel layer".into());
                }
                let width = art.glyph_width();
                let transparent =
                    glyph.bytes().all(|b| b == b'.') || glyph.bytes().all(|b| b == b' ');
                if width == 0 || glyph.len() != width || !glyph.is_ascii() {
                    return Err(format!("expected a {width}-byte ASCII glyph"));
                }
                let existing = art.palette.get(glyph);
                if let Some(hex) = color {
                    if !hex.is_ascii() || transparent || existing.is_some_and(|old| old != hex) {
                        return Err("cannot redefine a palette key".into());
                    }
                    parse_hex_rgba(hex)?;
                } else if existing.is_none() && !transparent {
                    return Err("unknown palette glyph".into());
                }
                let current;
                let locations = match colors {
                    Some(map) => map,
                    None => {
                        current = self.compile(key)?.locations;
                        &current
                    }
                };
                let SourceMap::Pixels { frames } = locations else {
                    return Err("missing pixel ownership map".into());
                };
                let region = frames
                    .iter()
                    .find(|f| f.action == *action && f.beat == *beat)
                    .and_then(|f| f.parts.get(part))
                    .ok_or("missing part or beat")?;
                let mut rows = art
                    .layers
                    .iter()
                    .find(|l| l.part == *part)
                    .and_then(|l| l.frames.get(region.source_frame))
                    .ok_or("missing source frame")?
                    .clone();
                let old = match &edit.change {
                    Change::PaintPixel { canvas: [x, y], .. } => {
                        let [col, row] = region
                            .source_pixel(*x, *y)
                            .ok_or("pixel is not visible for the requested part and beat")?;
                        let row = rows.get_mut(row as usize).ok_or("bad source row")?;
                        let start = col as usize * width;
                        let range = start..start + width;
                        let prior = row
                            .get(range.clone())
                            .ok_or("missing source pixel")?
                            .to_owned();
                        row.replace_range(range, glyph);
                        prior
                    }
                    Change::RecolorVisible { from, .. } => {
                        if from.len() != width || !art.palette.contains_key(from) {
                            return Err("unknown source glyph".into());
                        }
                        region.recolor(&mut rows, from, glyph)?;
                        from.clone()
                    }
                    _ => unreachable!(),
                };
                if old == *glyph {
                    return Err("unchanged pixel".into());
                }
                if locks.contains(&Lock::Shape) {
                    let alpha = |swatch: Option<&String>| {
                        swatch.map_or(Ok(0), |hex| parse_hex_rgba(hex).map(|c| c[3]))
                    };
                    if alpha(art.palette.get(&old))? != alpha(existing.or(color.as_ref()))? {
                        return Err("shape lock forbids an opacity change".into());
                    }
                }
                let Some(Representation::Pixels(art)) = self.representations.get_mut(key) else {
                    unreachable!()
                };
                if let Some(hex) = color {
                    art.palette.insert(glyph.clone(), hex.clone());
                }
                self.store_pixel_frame(key, part, action, *beat, rows)?;
            }
            Change::ShiftLayer {
                action,
                beat,
                delta_px,
            } => {
                self.edit_layer_key(key, part, action, *beat, |key| {
                    for (s, delta) in key.shift.iter_mut().zip(delta_px) {
                        *s += delta;
                    }
                })?;
            }
            change => {
                let Some(Representation::Surface(model)) = self.representations.get_mut(key) else {
                    return Err("expected surface".into());
                };
                let node = model.nodes.get_mut(part).ok_or("missing surface node")?;
                let patches = &mut node.patches;
                match change {
                    Change::Bind { binding } => node.binding = *binding,
                    Change::AddPatch { patch, source } => {
                        if patches.contains_key(patch) {
                            return Err("patch already exists".into());
                        }
                        patches.insert(patch.clone(), source.clone());
                    }
                    Change::RemovePatch { patch } => {
                        patches.remove(patch).ok_or("unknown patch")?;
                    }
                    Change::RecolorPatch {
                        patch,
                        rgb,
                        roughness,
                    } => {
                        let target = patches.get_mut(patch).ok_or("unknown patch")?;
                        let apply = |material: &mut crate::pipelines::surface::Material| {
                            material.rgb = *rgb;
                            if let Some(value) = roughness {
                                material.roughness = *value;
                            }
                        };
                        apply(&mut target.material);
                        target.material.validate()?;
                        if let Shape::Points { points } = &mut target.shape {
                            for point in points.values_mut() {
                                if let Some(material) = &mut point.material {
                                    apply(material);
                                }
                            }
                        }
                    }
                    Change::MovePatch { patch, delta } => {
                        let target = patches.get_mut(patch).ok_or("unknown patch")?;
                        for (v, d) in target.center.iter_mut().zip(delta) {
                            *v += d;
                        }
                    }
                    Change::AddPoint {
                        patch,
                        point_id,
                        point,
                    }
                    | Change::UpdatePoint {
                        patch,
                        point_id,
                        point,
                    } => {
                        let Shape::Points { points } =
                            &mut patches.get_mut(patch).ok_or("unknown patch")?.shape
                        else {
                            return Err("expected an explicit point patch".into());
                        };
                        let replace = matches!(change, Change::UpdatePoint { .. });
                        if points.contains_key(point_id) != replace {
                            return Err(if replace {
                                format!("unknown point: {point_id}")
                            } else {
                                format!("point already exists: {point_id}")
                            });
                        }
                        points.insert(point_id.clone(), point.clone());
                    }
                    Change::RefineEdge {
                        patch,
                        point_id,
                        parents,
                    }
                    | Change::RepairGap {
                        patch,
                        point_id,
                        parents,
                        ..
                    } => {
                        storage::check_id(point_id).map_err(|e| e.to_string())?;
                        let target = patches.get_mut(patch).ok_or("unknown patch")?;
                        let Shape::Points { points } = &target.shape else {
                            return Err("expected an explicit point patch".into());
                        };
                        if points.contains_key(point_id) {
                            return Err(format!("point already exists: {point_id}"));
                        }
                        if points.len() >= VoxletLimits::default().max_surfel_points_per_asset {
                            return Err("refinement exceeds particle budget".into());
                        }
                        let parent_ids = parents.each_ref().map(String::as_str);
                        let child = match change {
                            Change::RefineEdge { .. } => {
                                target.edge_midpoint(parent_ids[0], parent_ids[1])?
                            }
                            Change::RepairGap { witnesses, .. } => {
                                let child = target
                                    .gap_midpoint(
                                        parent_ids,
                                        witnesses.each_ref().map(String::as_str),
                                    )?
                                    .ok_or("gap is unsupported for repair")?;
                                topology.check_repair_gap((key, part, patch), target, child.pos)?;
                                child
                            }
                            _ => unreachable!(),
                        };
                        observe(Midpoint {
                            child: point_id.as_str(),
                            parents: parent_ids,
                        })?;
                        let child_pos = child.pos;
                        let Shape::Points { points } = &mut target.shape else {
                            unreachable!()
                        };
                        points.insert(point_id.clone(), child);
                        if matches!(change, Change::RepairGap { .. }) {
                            topology.record_repair_gap(child_pos)?;
                        }
                    }
                    Change::CollapseEdge {
                        patch,
                        keep,
                        remove,
                    } => {
                        let target = patches.get_mut(patch).ok_or("unknown patch")?;
                        topology.check_collapse_edge((key, part, patch), target, keep, remove)?;
                        target.collapse_edge(keep, remove)?;
                        topology.record_collapse_edge(remove);
                    }
                    Change::RemovePoint { patch, point_id } => {
                        if patches
                            .get_mut(patch)
                            .ok_or("unknown patch")?
                            .remove_point(point_id)?
                        {
                            patches.remove(patch);
                        }
                    }
                    Change::Sculpt {
                        patch,
                        seed,
                        radius,
                        tool,
                    } => {
                        patches
                            .get_mut(patch)
                            .ok_or("unknown patch")?
                            .sculpt(seed, *radius, tool, observe)?;
                    }
                    Change::Resample { patch, spacing } => {
                        let patch = patches.get_mut(patch).ok_or("unknown patch")?;
                        if matches!(patch.shape, Shape::Points { .. }) {
                            return Err(
                                "raw points use sculpt with refine instead of parametric spacing"
                                    .into(),
                            );
                        }
                        patch.spacing = Some(*spacing);
                    }
                    Change::Draw { patch, stroke } => patches
                        .get_mut(patch)
                        .ok_or("unknown patch")?
                        .strokes
                        .push(stroke.clone()),
                    _ => unreachable!(),
                }
            }
        }
        Ok(())
    }

    fn pixel_layer(&mut self, key: &str, part: &str) -> Result<&mut Layer, String> {
        let Some(Representation::Pixels(art)) = self.representations.get_mut(key) else {
            return Err("expected pixel art".into());
        };
        art.layers
            .iter_mut()
            .find(|l| l.part == part)
            .ok_or("missing layer".into())
    }

    fn edit_layer_key(
        &mut self,
        key: &str,
        part: &str,
        action: &str,
        beat: usize,
        edit: impl FnOnce(&mut LayerKey),
    ) -> Result<(), String> {
        let clip = self.actions.get(action).ok_or("missing action")?;
        let count = clip.beats_ms.len();
        let peer = clip.seam_peer(beat);
        let layer = self.pixel_layer(key, part)?;
        let keys = layer
            .keys
            .entry(action.to_owned())
            .or_insert_with(|| vec![LayerKey::default(); count]);
        if beat >= keys.len() || keys.len() != count {
            return Err("invalid action beat".into());
        }
        edit(&mut keys[beat]);
        if let Some(peer) = peer {
            keys[peer] = keys[beat];
        }
        Ok(())
    }
}
