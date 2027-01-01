use super::{
    addresses::{self, Index, Key},
    Issue, Links, Mutation, Origin, Table, Target,
};
use crate::{identity::links::grid_cell, playback::Particle};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use voxlet_compiler::{
    entity::Change,
    pipelines::surface::{Midpoint, Tool},
};

#[derive(Debug, Default, Serialize)]
pub struct PatchReport {
    /// Counts refer to distinct addresses. A reused name goes in replaced only.
    pub retained: usize,
    pub added: usize,
    pub removed: usize,
    pub replaced: usize,
    pub unconfirmed: usize,
    pub derivations: Vec<Derivation>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub collapses: Vec<Collapse>,
    pub tracked: Vec<Tracked>,
}

#[derive(Debug, Serialize)]
pub struct Collapse {
    pub operation: usize,
    pub removed: String,
    pub kept: String,
}

#[derive(Debug, Serialize)]
pub struct Tracked {
    pub particle: Particle,
    pub status: AddressStatus,
}

#[derive(Debug, Serialize, Copy, Clone, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AddressStatus {
    Retained,
    Removed,
    Replaced,
    Unconfirmed,
}

impl AddressStatus {
    fn issue(self) -> Option<&'static str> {
        match self {
            Self::Retained => None,
            Self::Removed => Some("address_lost"),
            Self::Replaced => Some("address_replaced"),
            Self::Unconfirmed => Some("origin_unconfirmed"),
        }
    }
}

#[derive(Debug, Serialize)]
pub struct Derivation {
    pub operation: usize,
    pub child: String,
    pub parents: [String; 2],
    #[serde(skip_serializing_if = "Option::is_none")]
    pub witnesses: Option<[String; 2]>,
    pub weights: [f32; 2],
    pub inheritance: Inheritance,
}

#[derive(Debug, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Inheritance {
    Inherited { group: String },
    DifferentGroups,
    Unbound,
    Superseded,
}

enum Event<'a> {
    Reset,
    Cut(&'a str),
    Collapse {
        operation: usize,
        keep: &'a str,
        remove: &'a str,
    },
    Refine {
        witnesses: Option<[&'a str; 2]>,
        children: Vec<Derivation>,
    },
}

/// Events retain the same flattened order as Document::apply_batch, including
/// unrelated edits. Two refinement passes can therefore reference one another.
pub(super) struct History<'a> {
    steps: BTreeMap<usize, (&'a str, Event<'a>)>,
    remaining: usize,
    track: &'a [Particle],
}

impl<'a> History<'a> {
    pub fn new(target: &Target<'a>, changes: &'a [Mutation]) -> Self {
        let mut steps = BTreeMap::new();
        let edits = changes
            .iter()
            .flat_map(|m| m.ops.iter().map(move |e| (&m.rep, e)));
        for (i, (rep, edit)) in edits.enumerate() {
            if rep != target.surface || edit.part != target.part {
                continue;
            }
            // A split may create backing under the name of an earlier, fully
            // removed patch. It leaves the unselected source points untouched.
            let backing;
            let (patch, event) = match &edit.change {
                Change::Split(split) => {
                    backing = split.inferred_patch_id();
                    (&backing, Event::Reset)
                }
                Change::RemovePatch { patch } | Change::AddPatch { patch, .. } => {
                    (patch, Event::Reset)
                }
                Change::RemovePoint { patch, point_id }
                | Change::AddPoint {
                    patch, point_id, ..
                } => (patch, Event::Cut(point_id)),
                Change::CollapseEdge {
                    patch,
                    keep,
                    remove,
                } => (
                    patch,
                    Event::Collapse {
                        operation: i,
                        keep,
                        remove,
                    },
                ),
                Change::Sculpt {
                    patch,
                    tool: Tool::Refine { .. },
                    ..
                }
                | Change::RefineEdge { patch, .. } => (
                    patch,
                    Event::Refine {
                        witnesses: None,
                        children: Vec::new(),
                    },
                ),
                Change::RepairGap {
                    patch, witnesses, ..
                } => (
                    patch,
                    Event::Refine {
                        witnesses: Some([witnesses[0].as_str(), witnesses[1].as_str()]),
                        children: Vec::new(),
                    },
                ),
                _ => continue,
            };
            if let Some(&name) = target.patches.get(patch.as_str()) {
                steps.insert(i, (name, event));
            }
        }
        Self {
            steps,
            track: target.track,
            remaining: voxlet_format::VoxletLimits::default().max_uncompressed_bytes,
        }
    }

    pub fn observe(&mut self, operation: usize, mid: Midpoint<'_>) -> Result<(), String> {
        let Some((
            _,
            Event::Refine {
                witnesses,
                children,
            },
        )) = self.steps.get_mut(&operation)
        else {
            return Ok(());
        };
        let witnesses = witnesses.map(|w| w.map(str::to_owned));
        let witness_bytes = witnesses.as_ref().map_or(0, |w| w[0].len() + w[1].len());
        let cost = std::mem::size_of::<Derivation>()
            + mid.child.len()
            + mid.parents[0].len()
            + mid.parents[1].len()
            + witness_bytes;
        self.remaining = self
            .remaining
            .checked_sub(cost)
            .ok_or("refinement history exceeds workspace budget")?;
        children.push(Derivation {
            operation,
            child: mid.child.into(),
            parents: mid.parents.map(str::to_owned),
            witnesses,
            weights: [0.5, 0.5],
            inheritance: Inheritance::Unbound,
        });
        Ok(())
    }

    pub fn compare_patch(
        &mut self,
        patch: &str,
        old: &Index<'_>,
        new: Option<&Index<'_>>,
        origin: &Origin<'_>,
        table: Option<&mut Table>,
        issues: &mut Vec<Issue>,
    ) -> Result<PatchReport, String> {
        let mut report = PatchReport::default();
        let mut owners = BTreeMap::<String, usize>::new();
        let mut reset = false;
        let mut cut = BTreeSet::new();
        let mut collapsed_candidates = BTreeMap::new();
        let mut latest = BTreeMap::<String, usize>::new();
        let mut groups = None;
        let mut grid = false;
        if let Some(table) = table {
            match &mut table.links {
                Links::Groups { groups: bindings } => {
                    for (i, g) in bindings.iter().enumerate() {
                        for p in g.particles.iter().filter(|p| addresses::patch(p) == patch) {
                            if !old.keys.contains(&Key::of(p)) {
                                return Err(format!(
                                    "{patch}/{}: unresolvable base particle",
                                    g.id
                                ));
                            }
                            if let Particle::Point { point_id, .. } = p {
                                owners.insert(point_id.clone(), i);
                            }
                        }
                    }
                    groups = Some(bindings);
                }
                Links::Grid { .. } => {
                    if !old.named {
                        return Err("grid identity requires a named point patch".into());
                    }
                    grid = true;
                }
            }
        }
        for (name, event) in self.steps.values_mut() {
            if *name != patch {
                continue;
            }
            match event {
                Event::Reset => {
                    reset = true;
                    owners.clear();
                    latest.clear();
                    collapsed_candidates.clear();
                }
                Event::Cut(id) => {
                    cut.insert(*id);
                    collapsed_candidates.remove(*id);
                    owners.remove(*id);
                    latest.remove(*id);
                }
                Event::Collapse {
                    operation,
                    keep,
                    remove,
                } => {
                    let cost = std::mem::size_of::<Collapse>() + remove.len() + keep.len();
                    self.remaining = self
                        .remaining
                        .checked_sub(cost)
                        .ok_or("refinement history exceeds workspace budget")?;
                    report.collapses.push(Collapse {
                        operation: *operation,
                        removed: (*remove).to_owned(),
                        kept: (*keep).to_owned(),
                    });
                    if collapsed_candidates.remove(*remove).is_none()
                        && !reset
                        && *remove != *keep
                        && !cut.contains(*remove)
                        && !cut.contains(*keep)
                        && !latest.contains_key(*remove)
                        && !latest.contains_key(*keep)
                        && old.keys.contains(&Key::Point(remove))
                        && old.keys.contains(&Key::Point(keep))
                        && owners
                            .get(*remove)
                            .is_some_and(|r| owners.get(*keep) == Some(r))
                    {
                        collapsed_candidates.insert(*remove, *keep);
                    }
                    cut.insert(*remove);
                    owners.remove(*remove);
                    latest.remove(*remove);
                }
                Event::Refine { children, .. } => {
                    for mut child in children.drain(..) {
                        collapsed_candidates.remove(child.child.as_str());
                        // A split can free a name for a subsequent refinement.
                        owners.remove(&child.child);
                        let mut owner = None;
                        let mut missing = false;
                        let mut conflict = false;
                        for contributor in
                            child.parents.iter().chain(child.witnesses.iter().flatten())
                        {
                            match owners.get(contributor).copied() {
                                Some(group) => match owner {
                                    None => owner = Some(group),
                                    Some(prev) if prev != group => conflict = true,
                                    Some(_) => {}
                                },
                                None => missing = true,
                            }
                        }
                        if conflict {
                            child.inheritance = Inheritance::DifferentGroups;
                        } else if let Some(group) = owner.filter(|_| !missing) {
                            owners.insert(child.child.clone(), group);
                        }
                        latest.insert(child.child.clone(), report.derivations.len());
                        report.derivations.push(child);
                    }
                }
            }
        }
        let exists = |key: Key<'_>| new.is_some_and(|idx| idx.keys.contains(&key));
        let status = |key: Key<'_>| {
            if !exists(key) {
                AddressStatus::Removed
            } else if reset
                || matches!(key, Key::Point(name) if cut.contains(name) || latest.contains_key(name))
            {
                AddressStatus::Replaced
            } else if !origin.confirms(key) {
                AddressStatus::Unconfirmed
            } else {
                AddressStatus::Retained
            }
        };
        for p in self.track {
            let key = Key::of(p);
            if !old.keys.contains(&key) {
                return Err(format!(
                    "{patch}: tracked address is missing from the base revision"
                ));
            }
            report.tracked.push(Tracked {
                particle: p.clone(),
                status: status(key),
            });
        }
        let mut grid_changed = reset || new.is_none_or(|n| !n.named);
        for &key in &old.keys {
            match status(key) {
                AddressStatus::Removed => report.removed += 1,
                AddressStatus::Replaced => report.replaced += 1,
                AddressStatus::Unconfirmed => report.unconfirmed += 1,
                AddressStatus::Retained => {
                    report.retained += 1;
                    continue;
                }
            }
            if grid && is_grid(key) {
                grid_changed = true;
            }
        }
        if let Some(new) = new {
            for &key in new.keys.difference(&old.keys) {
                report.added += 1;
                if grid && is_grid(key) {
                    grid_changed = true;
                }
            }
        }
        if grid && grid_changed {
            issues.push(Issue {
                patch: Some(patch.into()),
                ..Issue::scope("grid_membership_changed")
            });
        }
        let safe_collapsed: BTreeSet<&str> = if reset {
            BTreeSet::new()
        } else {
            collapsed_candidates
                .into_iter()
                .filter(|&(removed, kept)| {
                    origin.confirms(Key::Point(removed))
                        && status(Key::Point(removed)) == AddressStatus::Removed
                        && status(Key::Point(kept)) == AddressStatus::Retained
                })
                .map(|(removed, _)| removed)
                .collect()
        };
        if let Some(bindings) = groups.as_ref() {
            for g in bindings.iter() {
                for p in g.particles.iter().filter(|p| addresses::patch(p) == patch) {
                    let key = Key::of(p);
                    if matches!(key, Key::Point(id) if safe_collapsed.contains(id)) {
                        continue;
                    }
                    if let Some(reason) = status(key).issue() {
                        issues.push(Issue {
                            reason,
                            patch: Some(patch.into()),
                            group: Some(g.id.clone()),
                            particle: Some(p.clone()),
                        });
                    }
                }
            }
        }
        if let Some(bindings) = groups.as_mut().filter(|_| !safe_collapsed.is_empty()) {
            for g in bindings.iter_mut() {
                g.particles.retain(|p| {
                    !matches!(
                        p,
                        Particle::Point {
                            patch: p_patch,
                            point_id,
                        } if p_patch == patch && safe_collapsed.contains(point_id.as_str())
                    )
                });
            }
        }
        for (index, child) in report.derivations.iter_mut().enumerate() {
            if latest.get(&child.child) != Some(&index) || !exists(Key::Point(&child.child)) {
                child.inheritance = Inheritance::Superseded;
                continue;
            }
            if let Some(bindings) = groups.as_mut() {
                if let Some(&owner) = owners.get(&child.child) {
                    let group = &mut bindings[owner];
                    let particle = Particle::Point {
                        patch: patch.into(),
                        point_id: child.child.clone(),
                    };
                    // `latest` visits each child ID at most once, so only a reused
                    // original ID can already be present in `group.particles`.
                    if !old.keys.contains(&Key::Point(&child.child))
                        || !group.particles.contains(&particle)
                    {
                        group.particles.push(particle);
                    }
                    child.inheritance = Inheritance::Inherited {
                        group: group.id.clone(),
                    };
                }
            }
        }
        Ok(report)
    }
}

fn is_grid(key: Key<'_>) -> bool {
    matches!(key,Key::Point(id) if grid_cell(id).is_ok())
}
