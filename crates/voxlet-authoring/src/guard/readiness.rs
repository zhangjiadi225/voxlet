//! A saved work-in-progress may have no checks. Track the difference between
//! replaying a clip and meeting a declared goal on the part that changed.
use super::{Check, Compilation, Mutation, Policy, Report};
use crate::playback::{pixel_frame, Replay};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use voxlet_compiler::entity::{Change, Document, SourceMap};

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
    pub uncovered: BTreeSet<String>,
    pub playback_error: Option<String>,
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
    fn covers(&self, doc: &Document, part: &str) -> bool {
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

pub(crate) fn track_scope<'a>(
    doc: &'a Document,
    changes: &'a [Mutation],
) -> BTreeMap<(&'a str, &'a str), BTreeSet<String>> {
    let mut tracks = BTreeMap::<(&str, &str), BTreeSet<String>>::new();
    for change in changes {
        for edit in &change.ops {
            if let Change::Animate {
                action, angles_deg, ..
            } = &edit.change
            {
                for rep in doc
                    .representations
                    .keys()
                    .filter(|r| angles_deg.is_some() || *r == &change.rep)
                {
                    tracks
                        .entry((rep, action))
                        .or_default()
                        .insert(edit.part.clone());
                }
            }
        }
    }
    tracks
}

impl Policy {
    pub(super) fn tracks(
        &self,
        doc: &Document,
        build: &Compilation,
        report: &Report,
        changes: &[Mutation],
    ) -> Vec<TrackProof> {
        track_scope(doc, changes)
            .into_iter()
            .map(|((rep, name), parts)| {
                let action = &doc.actions[name];
                let product = build
                    .product(rep)
                    .expect("every compiled representation has a decoded product");
                let verify = || -> Result<(), String> {
                    let actor = &product
                        .bundle
                        .actors
                        .first()
                        .ok_or("missing preview actor")?
                        .id;
                    let mut replay = Replay::new(&product.bundle);
                    replay.play(actor, name)?;
                    for (i, &ms) in action.beats_ms.iter().enumerate() {
                        let frame = replay.at(ms)?;
                        let pose = frame.actor(actor)?;
                        if let SourceMap::Pixels { frames } = &product.locations {
                            let pixels = pixel_frame(&product.bundle, frames, &frame, pose)?;
                            if pixels.map.action != name
                                || pixels.map.beat != action.sampled_beat(i)
                            {
                                return Err(format!(
                                    "{name} at {ms} ms: unexpected displayed drawing"
                                ));
                            }
                        } else if pose.surfels.is_empty() {
                            return Err("clip has no particle draws".into());
                        }
                    }
                    Ok(())
                };
                let goals = report.coverage.get(rep).and_then(|a| a.get(name));
                let uncovered = parts
                    .iter()
                    .filter(|part| {
                        !goals.is_some_and(|ids| {
                            ids.iter().any(|id| self.rules[id].test.covers(doc, part))
                        })
                    })
                    .cloned()
                    .collect();
                TrackProof {
                    rep: rep.into(),
                    action: name.into(),
                    parts,
                    beats_ms: action.beats_ms.clone(),
                    uncovered,
                    playback_error: verify().err(),
                }
            })
            .collect()
    }
}
