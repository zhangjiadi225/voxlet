//! Mutable scratch workspace for bounded multi-pass surface adaptation.
use crate::identity::{Group, Table};
use crate::shape_math::charge_edit_bytes;
use std::collections::{BTreeMap, BTreeSet};
use voxlet_compiler::entity::{Change, Document, Edit, Representation};
use voxlet_compiler::pipelines::surface::{MorphPointAddress, OrientedPoint, Patch, Region, Shape};
use voxlet_format::VoxletLimits;

/// Scratch patch state, protection sets, emitted raw edits, and counters for one adapt run.
pub(super) struct Workspace {
    pub(super) patch: Patch,
    pub(super) seeds: BTreeSet<String>,
    pub(super) pinned: BTreeSet<String>,
    pub(super) reserved: BTreeSet<String>,
    pub(super) ops: Vec<Edit>,
    pub(super) moved: BTreeSet<String>,
    pub(super) split: usize,
    pub(super) merged: usize,
    pub(super) repaired: usize,
    pub(super) removed_unmoved: usize,
    part: String,
    patch_name: String,
    revision: String,
    births: BTreeSet<String>,
    removed: BTreeSet<String>,
    next_birth: usize,
    remaining_bytes: usize,
    max_points: usize,
}

impl Workspace {
    /// Initialize a workspace for the target surface group and collect all reserved point IDs.
    pub(super) fn new(
        doc: &Document,
        table: &Table,
        group: &Group,
        protected: &BTreeMap<String, BTreeSet<String>>,
    ) -> Result<Self, String> {
        let (patch, patch_name, seeds) = super::super::scope(doc, table, group)?;
        let Shape::Points { points } = &patch.shape else {
            return Err("requires an explicit point patch".into());
        };
        let limits = VoxletLimits::default();
        if points.len() > limits.max_surfel_points_per_asset {
            return Err("surface adapt exceeds particle budget".into());
        }

        let pinned = protected.get(patch_name).cloned().unwrap_or_default();
        if seeds.iter().any(|id| pinned.contains(id)) {
            return Err("surface adapt seeds overlap pinned points".into());
        }

        let Some(Representation::Surface(model)) = doc.representations.get(&table.surface) else {
            return Err("expected a particle representation".into());
        };

        let mut reserved = BTreeSet::new();
        for stroke in &patch.strokes {
            match &stroke.region {
                Region::Point { id } => {
                    reserved.insert(id.clone());
                }
                Region::Points { ids } => {
                    reserved.extend(ids.iter().cloned());
                }
                Region::Band { .. } | Region::Selection { .. } => {}
            }
        }
        for spec in model.morph_targets.values() {
            if spec.part != table.part {
                continue;
            }
            for addr in spec
                .deltas
                .iter()
                .map(|delta| &delta.address)
                .chain(&spec.critical_points)
            {
                if let MorphPointAddress::Named {
                    patch: target_patch,
                    point_id,
                } = addr
                {
                    if target_patch == patch_name {
                        reserved.insert(point_id.clone());
                    }
                }
            }
        }

        Ok(Self {
            patch: patch.clone(),
            seeds,
            pinned,
            reserved,
            ops: Vec::new(),
            moved: BTreeSet::new(),
            split: 0,
            merged: 0,
            repaired: 0,
            removed_unmoved: 0,
            part: table.part.clone(),
            patch_name: patch_name.to_owned(),
            revision: sanitize_revision(&table.revision),
            births: BTreeSet::new(),
            removed: BTreeSet::new(),
            next_birth: 0,
            remaining_bytes: limits.max_uncompressed_bytes,
            max_points: limits.max_surfel_points_per_asset,
        })
    }

    /// Whether `id` was inserted during this adapt run rather than present originally.
    pub(super) fn is_birth(&self, id: &str) -> bool {
        self.births.contains(id)
    }

    /// Borrow the current raw point map of the scratch patch.
    pub(super) fn points(&self) -> &BTreeMap<String, OrientedPoint> {
        let Shape::Points { points } = &self.patch.shape else {
            unreachable!("workspace patch validated as explicit points");
        };
        points
    }

    /// Emit `UpdatePoint` for an existing point and record original-point motion.
    pub(super) fn update(&mut self, id: String, point: OrientedPoint) -> Result<(), String> {
        if self.pinned.contains(&id) {
            return Err(format!("surface adapt cannot update pinned point: {id}"));
        }
        if !self.points().contains_key(&id) {
            return Err(format!("unknown point: {id}"));
        }
        let record_moved = !self.births.contains(&id);
        self.push_update(id, point, record_moved)
    }

    /// Emit `UpdatePoint` for a newly birthed point without counting it as a moved original.
    pub(super) fn position_birth(
        &mut self,
        id: String,
        point: OrientedPoint,
    ) -> Result<(), String> {
        if !self.births.contains(&id) || !self.points().contains_key(&id) {
            return Err(format!("unknown birth point: {id}"));
        }
        self.push_update(id, point, false)
    }

    /// Collapse `remove` into `keep`, updating the scratch patch, ownership sets, and counters.
    pub(super) fn collapse(&mut self, keep: &str, remove: &str) -> Result<(), String> {
        if keep == remove {
            return Err("cannot collapse a point into itself".into());
        }
        if self.pinned.contains(keep) || self.pinned.contains(remove) {
            return Err("cannot collapse pinned surface point".into());
        }
        if self.reserved.contains(remove) {
            return Err(format!("cannot collapse reserved surface point: {remove}"));
        }
        // Births inherit ownership later during migration and are absent from `seeds`,
        // so neither endpoint of a collapse may be a birth.
        if self.births.contains(keep) || self.births.contains(remove) {
            return Err("cannot collapse newly birthed surface point".into());
        }
        if self.seeds.contains(keep) != self.seeds.contains(remove) {
            return Err("collapse endpoints must share ownership".into());
        }
        self.charge_op(keep.len().saturating_add(remove.len()))?;
        self.patch.collapse_edge(keep, remove)?;

        self.ops.push(Edit {
            part: self.part.clone(),
            change: Change::CollapseEdge {
                patch: self.patch_name.clone(),
                keep: keep.to_owned(),
                remove: remove.to_owned(),
            },
        });
        self.reserved.insert(keep.to_owned());
        self.removed.insert(remove.to_owned());
        self.seeds.remove(remove);
        self.merged = self.merged.saturating_add(1);
        if !self.moved.contains(remove) {
            self.removed_unmoved = self.removed_unmoved.saturating_add(1);
        }
        Ok(())
    }

    /// Emit `RefineEdge` or `RepairGap`, insert the compiler-validated child into scratch, and return its ID.
    pub(super) fn birth(
        &mut self,
        parents: [String; 2],
        witnesses: Option<[String; 2]>,
        point: OrientedPoint,
    ) -> Result<String, String> {
        if self.points().len() >= self.max_points {
            return Err("surface adapt exceeds particle budget".into());
        }
        if parents[0] == parents[1]
            || !self.points().contains_key(&parents[0])
            || !self.points().contains_key(&parents[1])
        {
            return Err("surface adapt birth requires distinct existing parents".into());
        }
        if let Some(w) = &witnesses {
            if w[0] == w[1]
                || !self.points().contains_key(&w[0])
                || !self.points().contains_key(&w[1])
            {
                return Err("surface adapt gap repair requires distinct existing witnesses".into());
            }
        }

        let (id, next_ordinal) = self.next_birth_id()?;
        let mut extra_bytes = id
            .len()
            .saturating_add(parents[0].len())
            .saturating_add(parents[1].len());
        if let Some(w) = &witnesses {
            extra_bytes = extra_bytes
                .saturating_add(w[0].len())
                .saturating_add(w[1].len());
        }
        self.charge_op(extra_bytes)?;
        self.next_birth = next_ordinal;

        let is_gap = witnesses.is_some();
        let change = match witnesses {
            Some(witnesses) => Change::RepairGap {
                patch: self.patch_name.clone(),
                point_id: id.clone(),
                parents,
                witnesses,
            },
            None => Change::RefineEdge {
                patch: self.patch_name.clone(),
                point_id: id.clone(),
                parents,
            },
        };
        self.ops.push(Edit {
            part: self.part.clone(),
            change,
        });
        self.points_mut().insert(id.clone(), point);
        self.reserved.insert(id.clone());
        self.births.insert(id.clone());
        if is_gap {
            self.repaired = self.repaired.saturating_add(1);
        } else {
            self.split = self.split.saturating_add(1);
        }
        Ok(id)
    }

    fn points_mut(&mut self) -> &mut BTreeMap<String, OrientedPoint> {
        let Shape::Points { points } = &mut self.patch.shape else {
            unreachable!("workspace patch validated as explicit points");
        };
        points
    }

    fn push_update(
        &mut self,
        id: String,
        point: OrientedPoint,
        record_moved: bool,
    ) -> Result<(), String> {
        self.charge_op(id.len())?;
        self.ops.push(Edit {
            part: self.part.clone(),
            change: Change::UpdatePoint {
                patch: self.patch_name.clone(),
                point_id: id.clone(),
                point: point.clone(),
            },
        });
        self.points_mut().insert(id.clone(), point);
        if record_moved {
            self.moved.insert(id);
        }
        Ok(())
    }

    fn charge_op(&mut self, extra_bytes: usize) -> Result<(), String> {
        let bytes = std::mem::size_of::<Edit>()
            .saturating_add(self.part.len())
            .saturating_add(self.patch_name.len())
            .saturating_add(extra_bytes);
        charge_edit_bytes(&mut self.remaining_bytes, bytes)
    }

    fn next_birth_id(&self) -> Result<(String, usize), String> {
        let mut ordinal = self.next_birth;
        loop {
            let id = format!("adapt_{}.{ordinal}", self.revision);
            let next = ordinal
                .checked_add(1)
                .ok_or("surface adapt birth ordinal overflow")?;
            if !self.points().contains_key(&id)
                && !self.removed.contains(&id)
                && !self.reserved.contains(&id)
            {
                return Ok((id, next));
            }
            ordinal = next;
        }
    }
}

fn sanitize_revision(revision: &str) -> String {
    let sanitized: String = revision
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if sanitized.is_empty() {
        "rev".to_owned()
    } else {
        sanitized
    }
}
