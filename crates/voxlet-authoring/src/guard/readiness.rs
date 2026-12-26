//! A saved work-in-progress may have no checks. Track the difference between
//! replaying a clip and meeting a declared goal on the part that changed.
use super::{Check, Compilation, Finding, Mutation, Policy, Report, Status};
use crate::playback::{pixel_frame, Replay, SampleTime, Schedule};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use voxlet_compiler::entity::{Change, Document, Product, Selector, SourceMap};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RequiredView {
    pub rep: String,
    pub action: String,
    pub time_ms: u32,
    pub view_deg: [f32; 2],
    pub size: [u32; 2],
    #[serde(default)]
    pub full_detail: bool,
}

#[derive(Debug, Serialize)]
pub struct TrackProof {
    pub rep: String,
    pub action: String,
    pub parts: BTreeSet<String>,
    pub beats_ms: Vec<u32>,
    pub samples: Vec<SampleTime>,
    /// Additional checks at edited instants no longer in the source (deletions).
    /// Keep these on the transaction so a revision's normal report is reproducible.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub supplemental_checks: BTreeMap<String, Finding>,
    pub uncovered: BTreeSet<String>,
    pub playback_error: Option<String>,
}

impl TrackProof {
    pub(super) fn passed(&self) -> bool {
        self.playback_error.is_none()
            && self
                .supplemental_checks
                .values()
                .all(|f| f.status == Status::Pass)
    }
}

impl Finding {
    fn sampled(&self, ms: u32) -> bool {
        self.evidence["samples"].as_array().is_some_and(|samples| {
            samples
                .binary_search_by_key(&Some(u64::from(ms)), |s| s["time_ms"].as_u64())
                .is_ok()
        })
    }
}

impl Policy {
    /// Additive goals survive restart and become part of the accepted version.
    pub fn extend(&self, additional: &Self) -> Result<Self, String> {
        let mut next = self.clone();
        for (id, rule) in &additional.rules {
            if next.rules.insert(id.clone(), rule.clone()).is_some() {
                return Err(format!("cannot replace rule {id}"));
            }
        }
        for (id, view) in &additional.views {
            if next.views.insert(id.clone(), view.clone()).is_some() {
                return Err(format!("cannot replace required view {id}"));
            }
        }
        next.visual_review |= additional.visual_review;
        Ok(next)
    }

    pub fn needs_review(&self) -> bool {
        self.visual_review || !self.views.is_empty()
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn preserves(&self, original: &Self) -> Result<(), String> {
        let old = serde_json::to_value(original).map_err(|e| e.to_string())?;
        let new = serde_json::to_value(self).map_err(|e| e.to_string())?;
        let unchanged = |key: &str| {
            old[key]
                .as_object()
                .is_none_or(|m| m.iter().all(|(k, v)| new[key].get(k) == Some(v)))
        };
        if (original.visual_review && !self.visual_review)
            || !unchanged("rules")
            || !unchanged("views")
        {
            return Err("existing goals cannot be removed or changed".into());
        }
        Ok(())
    }
}

impl Check {
    fn samples_interval(&self) -> bool {
        matches!(
            self,
            Self::Motion { .. } | Self::Visible { .. } | Self::Separation { beat: None, .. }
        )
    }

    fn covers(&self, doc: &Document, part: &str, ms: Option<u32>) -> bool {
        // A check pinned to a drawing cannot approve a different point in
        // time. Whole-clip checks sample every driving track of their subjects.
        if let Some(ms) = ms {
            let beat = match self {
                Self::Motion { goal } if !(goal.window_ms[0]..=goal.window_ms[1]).contains(&ms) => {
                    return false
                }
                Self::Join { beat, .. }
                | Self::PixelContact { beat, .. }
                | Self::PosedRay { beat, .. }
                | Self::Separation {
                    beat: Some(beat), ..
                } => Some(*beat),
                _ => None,
            };
            if let Some(i) = beat {
                let action = &doc.actions[self.action()];
                let Some(&time) = action.beats_ms.get(i) else {
                    return false;
                };
                let same_seam = action.looped && time.abs_diff(ms) == action.duration_ms();
                if time != ms && !same_seam {
                    return false;
                }
            }
        }
        // Moving a joint also moves the descendants observed by a goal.
        let related = |id: &str| {
            let mut next = Some(id);
            while let Some(id) = next {
                if id == part {
                    return true;
                }
                next = doc.parts.get(id).and_then(|p| p.parent.as_deref());
            }
            false
        };
        match self {
            Self::Motion { goal } => related(&goal.moving.part) || related(&goal.reference.part),
            Self::Join {
                moving, reference, ..
            } => related(&moving.part) || related(&reference.part),
            Self::Separation { a, b, .. } => related(&a.part) || related(&b.part),
            Self::Visible { part, .. } => related(part),
            Self::PixelContact { first, second, .. } => related(first) || related(second),
            Self::PosedRay {
                expect: super::RayExpectation::Hit { target, .. },
                ..
            } => related(&target.part),
            _ => false,
        }
    }
}

type ChangedParts = BTreeMap<String, BTreeSet<Option<u32>>>;

pub(crate) fn track_scope<'a>(
    doc: &'a Document,
    changes: &'a [Mutation],
) -> BTreeMap<(&'a str, &'a str), ChangedParts> {
    let mut tracks = BTreeMap::<(&str, &str), ChangedParts>::new();
    for change in changes {
        for edit in &change.ops {
            let (action, local, time) = match &edit.change {
                Change::Animate {
                    action,
                    angles_deg,
                    track,
                    local,
                    ..
                } => (
                    action,
                    *local || (angles_deg.is_none() && track.is_none()),
                    None,
                ),
                Change::InsertKey { action, local, key }
                | Change::UpdateKey { action, local, key } => (action, *local, Some(key.ms())),
                Change::RemoveKey { action, local, ms } => (action, *local, Some(*ms)),
                _ => continue,
            };
            for rep in doc
                .representations
                .keys()
                .filter(|r| !local || *r == &change.rep)
            {
                tracks
                    .entry((rep, action))
                    .or_default()
                    .entry(edit.part.clone())
                    .or_default()
                    .insert(time);
            }
        }
    }
    tracks
}

/// One record per changed joint, with the dependent parts in the final tree.
/// Unchanged ancestors above both parents apply the same motion in either pose.
#[derive(Debug, Serialize)]
pub struct JointImpact {
    pub rep: String,
    pub descendants: BTreeSet<String>,
    pub actions: BTreeSet<String>,
}

fn ancestors<'a>(doc: &'a Document, part: &str) -> BTreeSet<&'a str> {
    let mut parents = BTreeSet::new();
    let mut next = doc.parts.get(part);
    while let Some(id) = next.and_then(|part| part.parent.as_deref()) {
        if !parents.insert(id) {
            break;
        }
        next = doc.parts.get(id);
    }
    parents
}

pub(super) fn joint_impacts(
    original: &Document,
    doc: &Document,
    changes: &[Mutation],
) -> Result<BTreeMap<String, JointImpact>, String> {
    let mut impacts = BTreeMap::new();
    let mut extracted = BTreeMap::new();
    for change in changes {
        for edit in &change.ops {
            if let Change::Split(split) = &edit.change {
                extracted.insert(split.new_part.as_str(), edit.part.as_str());
            }
            if !matches!(&edit.change, Change::SetJoint(_)) || impacts.contains_key(&edit.part) {
                continue;
            }
            let part = edit.part.as_str();
            // A part created earlier in the trial used to move with the
            // part it came from, including through nested extractions.
            let mut source = part;
            while let Some(parent) = extracted.get(source) {
                source = parent;
            }
            let mut old = ancestors(original, source);
            if source != part {
                old.insert(source);
            }
            let new = ancestors(doc, part);
            let drivers: BTreeSet<_> = old
                .symmetric_difference(&new)
                .copied()
                .chain(std::iter::once(part))
                .collect();
            let actions = doc
                .actions
                .iter()
                .filter(|(_, action)| drivers.iter().any(|id| action.has_motion(&change.rep, id)))
                .map(|(name, _)| name.clone())
                .collect();
            let descendants = doc
                .select(&Selector {
                    under: Some(edit.part.clone()),
                    ..Default::default()
                })?
                .into_iter()
                .filter(|id| *id != part)
                .map(str::to_owned)
                .collect();
            impacts.insert(
                edit.part.clone(),
                JointImpact {
                    rep: change.rep.clone(),
                    descendants,
                    actions,
                },
            );
        }
    }
    Ok(impacts)
}

impl Policy {
    fn check_edited_times(
        &self,
        doc: &Document,
        product: &Product,
        report: &Report,
        goals: &[String],
        parts: &ChangedParts,
    ) -> (BTreeSet<String>, BTreeMap<String, Finding>) {
        let mut missing = parts.clone();
        let mut supplemental = BTreeMap::new();
        for id in goals {
            let rule = &self.rules[id];
            let mut finding = &report.checks[id];
            let interval = rule.test.samples_interval();
            if interval {
                // Removing a key can also remove the only observation at its
                // time. Repeat each applicable goal, even if a second goal
                // has already covered this joint.
                let mut extra = BTreeSet::new();
                for (part, edited) in parts {
                    for &ms in edited.iter().flatten() {
                        if rule.test.covers(doc, part, Some(ms)) && !finding.sampled(ms) {
                            extra.insert(ms);
                        }
                    }
                }
                if !extra.is_empty() {
                    let extra: Vec<_> = extra.into_iter().collect();
                    supplemental.insert(id.clone(), rule.finding(doc, product, &extra));
                    finding = &supplemental[id];
                }
            }
            if finding.status == Status::Pass {
                for (part, times) in &mut missing {
                    times.retain(|&ms| {
                        !rule.test.covers(doc, part, ms)
                            || (interval && ms.is_some_and(|t| !finding.sampled(t)))
                    });
                }
            }
        }
        missing.retain(|_, times| !times.is_empty());
        (missing.into_keys().collect(), supplemental)
    }

    pub(super) fn tracks(
        &self,
        doc: &Document,
        build: &Compilation,
        before: &Report,
        report: &Report,
        changes: &[Mutation],
        joints: &BTreeMap<String, JointImpact>,
    ) -> Vec<TrackProof> {
        let mut scope = track_scope(doc, changes);
        // A shared off-beat change may leave the complete pixel representation
        // byte-identical. All existing policy checks still run on that product.
        scope.retain(|(rep, _), parts| {
            if before.artifacts.get(*rep) == report.artifacts.get(*rep) {
                parts.retain(|_, times| times.contains(&None));
            }
            !parts.is_empty()
        });
        for (part, impact) in joints {
            for action in &impact.actions {
                scope
                    .entry((&impact.rep, action))
                    .or_default()
                    .entry(part.clone())
                    .or_default()
                    .insert(None);
            }
        }
        scope
            .into_iter()
            .map(|((rep, name), parts)| {
                let action = &doc.actions[name];
                let product = build
                    .product(rep)
                    .expect("every compiled representation has a decoded product");
                let mut samples = Vec::new();
                let mut verify = || -> Result<(), String> {
                    let schedule = Schedule::new(doc, rep, name, parts.keys().map(String::as_str))?;
                    let edited: Vec<_> = parts.values().flatten().flatten().copied().collect();
                    samples = schedule.samples(&edited)?;
                    let actor = &product
                        .bundle
                        .actors
                        .first()
                        .ok_or("missing preview actor")?
                        .id;
                    let mut replay = Replay::new(&product.bundle);
                    replay.play(actor, name)?;
                    for time in &mut samples {
                        let ms = time.time_ms;
                        let frame = replay.at(ms)?;
                        let pose = frame.actor(actor)?;
                        if let SourceMap::Pixels { frames } = &product.locations {
                            let pixels = pixel_frame(&product.bundle, frames, &frame, pose)?;
                            time.check_pose_drawing(doc, pose, pixels.map)?;
                        } else if pose.surfels.is_empty() {
                            return Err("clip has no particle draws".into());
                        }
                    }
                    Ok(())
                };
                let playback_error = verify().err();
                let goals = report
                    .coverage
                    .get(rep)
                    .and_then(|a| a.get(name))
                    .map_or(&[][..], Vec::as_slice);
                let (uncovered, supplemental_checks) =
                    self.check_edited_times(doc, product, report, goals, &parts);
                TrackProof {
                    rep: rep.into(),
                    action: name.into(),
                    parts: parts.into_keys().collect(),
                    beats_ms: action.beats_ms.clone(),
                    samples,
                    supplemental_checks,
                    uncovered,
                    playback_error,
                }
            })
            .collect()
    }
}
