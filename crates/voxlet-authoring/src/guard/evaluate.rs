use super::{Check, Finding, Policy, RayExpectation, Report, Rule, Status};
use crate::playback::{locate, Replay, Schedule};
use glam::{Affine2, Vec3};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use voxlet_compiler::entity::{
    AngleKey, Change, Document, Edit, JointTrack, PoseKey, Product, Representation, SourceMap,
};

impl Policy {
    pub(super) fn evaluate<'a>(
        &self,
        doc: &Document,
        revision: String,
        artifacts: BTreeMap<String, String>,
        get: impl Fn(&str) -> Option<&'a Product>,
    ) -> Result<Report, String> {
        let mut report = Report {
            revision,
            policy_id: self.id()?,
            artifacts,
            checks: BTreeMap::new(),
            coverage: BTreeMap::new(),
        };
        for (id, rule) in &self.rules {
            if id.trim().is_empty() {
                return Err("empty rule ID".into());
            }
            let product = get(&rule.rep)
                .ok_or_else(|| format!("{id}: unknown representation {}", rule.rep))?;
            let finding = rule.finding(doc, product, &[]);
            if finding.status == Status::Pass {
                report
                    .coverage
                    .entry(rule.rep.clone())
                    .or_default()
                    .entry(rule.test.action().into())
                    .or_default()
                    .push(id.clone());
            }
            report.checks.insert(id.clone(), finding);
        }
        Ok(report)
    }
}

impl Rule {
    pub(super) fn finding(&self, doc: &Document, product: &Product, extra: &[u32]) -> Finding {
        let result = self.evaluate(doc, product, extra);
        let mut finding = result.unwrap_or_else(|reason| Finding {
            status: Status::Unknown,
            code: "insufficient_evidence".into(),
            subject: self.rep.clone(),
            evidence: json!({"reason":reason}),
            error: None,
            allowed_edits: vec![],
            retryable: false,
        });
        finding.allowed_edits.retain(|e| {
            doc.parts
                .get(&e.part)
                .is_some_and(|p| !p.locked.contains(&e.change.field()))
        });
        // Adding a new key at a sampled minimum changes the authored timing.
        // Only the caller can opt in to that change, never automatic repair.
        let mut insertions = Vec::new();
        finding.allowed_edits.retain(|e| {
            if matches!(e.change, Change::InsertKey { .. }) {
                insertions.push(e.clone());
                false
            } else {
                true
            }
        });
        if !insertions.is_empty() {
            finding.evidence["suggested_insertions"] = json!(insertions);
        }
        finding.retryable = !finding.allowed_edits.is_empty();
        finding
    }
}

fn test(
    code: &str,
    subject: &str,
    error: f32,
    evidence: Value,
    mut edits: Vec<Edit>,
) -> Result<Finding, String> {
    if !error.is_finite() {
        return Err("invalid measurement".into());
    }
    let passed = error <= 0.;
    if passed {
        edits.clear();
    }
    Ok(Finding {
        status: if passed { Status::Pass } else { Status::Fail },
        code: code.into(),
        subject: subject.into(),
        evidence,
        error: Some(error.max(0.)),
        retryable: !edits.is_empty(),
        allowed_edits: edits,
    })
}

fn nonnegative(v: f32) -> Result<f32, String> {
    if v.is_finite() && v >= 0. {
        Ok(v)
    } else {
        Err("expected a nonnegative tolerance".into())
    }
}

fn angle_edits(
    doc: &Document,
    rep: &str,
    action: &str,
    time_ms: u32,
    search: &[super::AngleSearch],
) -> Result<Vec<Edit>, String> {
    let mut edits = Vec::new();
    for joint in search {
        let clip = doc
            .actions
            .get(action)
            .ok_or("rest pose has no adjustable angle track")?;
        let ms = if clip.looped && time_ms == clip.duration_ms() {
            0
        } else {
            time_ms
        };
        let track = clip.track(rep, &joint.part);
        let Some(current) = clip.angle_at(rep, &joint.part, ms) else {
            if track.is_some() {
                // A TRS track may not be replaced with a single-axis rotation.
                continue;
            }
            return Err("joint has no angle track".into());
        };
        let local = clip
            .representation_tracks
            .get(rep)
            .is_some_and(|m| m.contains_key(&joint.part));
        let beat = clip.beats_ms.binary_search(&ms).ok();
        let current_key = match track {
            Some(JointTrack::Angle { keys }) => keys.iter().find(|k| k.ms == ms),
            _ => None,
        };
        for &delta in &joint.deltas_deg {
            let degrees = current + delta;
            let key = PoseKey::Angle(AngleKey {
                ms,
                deg: degrees,
                ease: current_key.and_then(|k| k.ease),
            });
            let action = action.to_owned();
            let change = if let (None, Some(beat)) = (track, beat) {
                Change::Angle {
                    action,
                    beat,
                    degrees,
                }
            } else if current_key.is_some() {
                Change::UpdateKey { action, local, key }
            } else {
                Change::InsertKey { action, local, key }
            };
            edits.push(Edit {
                part: joint.part.clone(),
                change,
            });
        }
    }
    Ok(edits)
}

fn ray_result(
    expect: &RayExpectation,
    actor: &str,
    hit: Option<(&str, &str, Option<&str>, [u8; 3])>,
    evidence: Value,
) -> Result<Finding, String> {
    let (subject, pass) = match expect {
        RayExpectation::Clear => (actor, hit.is_none()),
        RayExpectation::Hit {
            target,
            point_id,
            rgb,
        } => {
            let matches = hit.is_some_and(|(part, patch, id, color)| {
                part == target.part
                    && patch == target.patch
                    && point_id
                        .as_deref()
                        .is_none_or(|expected| Some(expected) == id)
                    && rgb.is_none_or(|c| c == color)
            });
            (target.part.as_str(), matches)
        }
    };
    test(
        "sampled_ray",
        subject,
        if pass { 0. } else { 1. },
        evidence,
        vec![],
    )
}

impl Rule {
    fn evaluate(
        &self,
        doc: &Document,
        product: &Product,
        extra: &[u32],
    ) -> Result<Finding, String> {
        let actor = &product
            .bundle
            .actors
            .first()
            .ok_or("missing preview actor")?
            .id;
        let beats = |action: &str| {
            if action == voxlet_compiler::entity::REST {
                return Ok(&[0][..]);
            }
            doc.actions
                .get(action)
                .map(|a| a.beats_ms.as_slice())
                .ok_or_else(|| format!("missing action {action}"))
        };
        let sampled = |action: &str, beat| {
            doc.actions
                .get(action)
                .map_or(beat, |a| a.sampled_beat(beat))
        };
        let model = || match &doc.representations[&self.rep] {
            Representation::Surface(m) => Ok(m),
            _ => Err("requires surface particles"),
        };
        match &self.test {
            Check::Motion { goal } => {
                let result = goal.measure_action(doc, &self.rep, product, actor, extra)?;
                test(
                    "motion",
                    &goal.moving.part,
                    if result.passed { 0. } else { 1. },
                    json!(result),
                    vec![],
                )
            }
            Check::Join {
                action,
                beat,
                moving,
                reference,
                tolerance,
                align,
                search,
            } => {
                let t = *beats(action)?.get(*beat).ok_or("missing beat")?;
                let mut replay = Replay::new(&product.bundle);
                replay.play(actor, action)?;
                let f = replay.at(t)?;
                let pose = f.actor(actor)?;
                let at = |m| locate(&product.bundle, &product.locations, &f, pose, m);
                let m = at(moving)?;
                let r = at(reference)?;
                let delta = Vec3::from(r.position) - Vec3::from(m.position);
                let drawing = if let SourceMap::Pixels { frames } = &product.locations {
                    let map = frames
                        .get(m.frame.ok_or("missing frame")?)
                        .ok_or("missing frame map")?;
                    let mut at = Schedule::new(doc, &self.rep, action, [])?.at(t);
                    at.check_pose_drawing(doc, pose, map)?;
                    Some(map)
                } else {
                    None
                };
                let sampled_beat = drawing.map_or_else(|| sampled(action, *beat), |map| map.beat);
                // A variant owns its drawing. Never write its adjustment to the logical clip.
                let mut edits = if pose.resolved.as_ref() == Some(action) {
                    angle_edits(doc, &self.rep, action, t, search)?
                } else {
                    Vec::new()
                };
                if *align {
                    let map = drawing.ok_or("shift repair needs pixel layers")?;
                    let mut shift = delta.truncate();
                    if let Some(parent) = &doc.parts[&moving.part].parent {
                        let tr = map
                            .parts
                            .get(parent)
                            .ok_or("missing parent layer")?
                            .transform;
                        shift = Affine2::from_cols_array(&tr)
                            .inverse()
                            .transform_vector2(shift);
                    }
                    if !shift.is_finite() {
                        return Err("invalid inverse parent transform".into());
                    }
                    edits.push(Edit {
                        part: moving.part.clone(),
                        change: Change::ShiftLayer {
                            action: map.action.clone(),
                            beat: sampled_beat,
                            delta_px: shift.to_array(),
                        },
                    });
                }
                test(
                    "anchor_gap",
                    &moving.part,
                    delta.length() - nonnegative(*tolerance)?,
                    json!({"time_ms":t,"beat":beat,"sampled_beat":sampled_beat,"clip":pose.resolved,"distance":delta.length(),"units":m.units,"from":m,"to":r}),
                    edits,
                )
            }
            Check::Fit {
                ring,
                shaft,
                min_gap,
                target_gap,
                detail,
            } => {
                let fit = model()?.fit(product, ring, shaft, *detail)?;
                let minimum = nonnegative(*min_gap)?;
                let edits = if let Some(margin) = target_gap {
                    if *margin < minimum {
                        return Err("target gap cannot weaken the minimum".into());
                    }
                    fit.correction(*margin)
                        .ok()
                        .map(|delta| Edit {
                            part: shaft.part.clone(),
                            change: Change::MovePatch {
                                patch: shaft.patch.clone(),
                                delta,
                            },
                        })
                        .into_iter()
                        .collect()
                } else {
                    vec![]
                };
                let measured = fit
                    .sampled_gap
                    .ok_or("decoded bore or shaft wall is absent")?;
                let gap = fit.design_gap.min(measured);
                let mut result = test("axial_fit", &shaft.part, minimum - gap, json!(fit), edits)?;
                // A plugged hole can have a correct nominal gap. Do not add a count
                // of rays to a world-space distance or move an already aligned shaft.
                if fit.blocked_rays > 0 || fit.tested_rays == 0 {
                    result.status = Status::Fail;
                    result.code = "blocked_bore".into();
                }
                Ok(result)
            }
            Check::Ray {
                origin,
                direction,
                detail,
                expect,
            } => {
                let hit = product.pick(*origin, *direction, *detail)?;
                ray_result(
                    expect,
                    actor,
                    hit.as_ref().map(|h| {
                        (
                            h.part.as_str(),
                            h.patch.as_str(),
                            h.point_id.as_deref(),
                            h.rgb,
                        )
                    }),
                    json!({"space":"model_rest","origin":origin,"direction":direction,"detail":detail,"expect":expect,"hit":hit}),
                )
            }
            Check::PosedRay {
                action,
                beat,
                origin,
                direction,
                detail,
                expect,
            } => {
                let time = *beats(action)?.get(*beat).ok_or("missing beat")?;
                let mut replay = Replay::new(&product.bundle);
                replay.play(actor, action)?;
                let frame = replay.at(time)?;
                let hit = crate::scene::posed_hit(product, &frame, *detail, *origin, *direction)?;
                ray_result(
                    expect,
                    actor,
                    hit.as_ref().map(|h| {
                        (
                            h.part.as_str(),
                            h.patch.as_str(),
                            h.point_id.as_deref(),
                            h.rgb,
                        )
                    }),
                    json!({"space":"world","time_ms":time,"beat":beat,"clip":frame.actor(actor)?.resolved,"sampled_beat":sampled(action,*beat),
                        "origin":origin,"direction":direction,"detail":detail,"expect":expect,"hit":hit}),
                )
            }
            Check::PixelContact {
                action,
                beat,
                first,
                second,
            } => {
                let SourceMap::Pixels { frames } = &product.locations else {
                    return Err("expected a pixel drawing".into());
                };
                let time = *beats(action)?.get(*beat).ok_or("missing beat")?;
                let mut replay = Replay::new(&product.bundle);
                replay.play(actor, action)?;
                let frame = replay.at(time)?;
                let pose = frame.actor(actor)?;
                let pixels = crate::playback::pixel_frame(&product.bundle, frames, &frame, pose)?;
                let pair = pixels.contact(first, second)?;
                test(
                    "visible_edge_contact",
                    first,
                    if pair.is_some() { 0. } else { 1. },
                    json!({"time_ms":time,"beat":beat,"clip":pose.resolved,"sampled_beat":pixels.map.beat,"neighbor":second,"adjacent_cells":pair}),
                    vec![],
                )
            }
            Check::Coverage {
                target,
                minimum,
                detail,
                refine,
            } => {
                if !(0.0..=1.0).contains(minimum) {
                    return Err("invalid coverage threshold".into());
                }
                let m = model()?;
                let result = m.coverage(product, target, *detail)?;
                let edits = if *refine {
                    let spacing = m.patch(target)?.spacing.unwrap_or(m.spacing) * 0.75;
                    vec![Edit {
                        part: target.part.clone(),
                        change: Change::Resample {
                            patch: target.patch.clone(),
                            spacing,
                        },
                    }]
                } else {
                    vec![]
                };
                test(
                    "surface_coverage",
                    &target.part,
                    *minimum - result.fraction,
                    json!(result),
                    edits,
                )
            }
            Check::Visible {
                part,
                action,
                min_pixels,
            } => {
                let SourceMap::Pixels { frames } = &product.locations else {
                    return Err("pixel visibility requires an ownership map".into());
                };
                if *min_pixels == 0 {
                    return Err("visible requires at least one pixel".into());
                }
                let mut replay = Replay::new(&product.bundle);
                replay.play(actor, action)?;
                let mut worst = u32::MAX;
                let mut evidence = Value::Null;
                let schedule = Schedule::new(doc, &self.rep, action, [part.as_str()])?;
                let mut times = schedule.samples(extra)?;
                for sample in &mut times {
                    let t = sample.time_ms;
                    let frame = replay.at(t)?;
                    let pose = frame.actor(actor)?;
                    let p = locate(
                        &product.bundle,
                        &product.locations,
                        &frame,
                        pose,
                        &crate::playback::Marker {
                            part: part.clone(),
                            anchor: None,
                            particle: None,
                        },
                    )?;
                    let visible = p.visible_pixels.ok_or("missing visible count")?;
                    let map = &frames[p.frame.ok_or("missing card frame")?];
                    sample.check_pose_drawing(doc, pose, map)?;
                    if visible < worst {
                        worst = visible;
                        let r = &map.parts[part];
                        evidence = json!({"time_ms":t,"visible":visible,"clip":pose.resolved,"sampled_beat":map.beat,"clipped":r.clipped,"occluded_by":r.occluded_by});
                    }
                }
                evidence["samples"] = json!(times);
                test(
                    "visible_pixels",
                    part,
                    min_pixels.saturating_sub(worst) as f32,
                    evidence,
                    vec![],
                )
            }
            Check::Separation {
                action,
                beat: selected,
                a,
                b,
                minimum,
                search,
            } => {
                let mut replay = Replay::new(&product.bundle);
                replay.play(actor, action)?;
                let schedule =
                    Schedule::new(doc, &self.rep, action, [a.part.as_str(), b.part.as_str()])?;
                let mut samples = if let Some(i) = selected {
                    vec![schedule.at(*beats(action)?.get(*i).ok_or("missing beat")?)]
                } else {
                    schedule.samples(extra)?
                };
                let mut closest = (f32::INFINITY, 0, action.clone());
                for (i, sample) in samples.iter_mut().enumerate() {
                    let frame = replay.at(sample.time_ms)?;
                    let pose = frame.actor(actor)?;
                    let at = |m| locate(&product.bundle, &product.locations, &frame, pose, m);
                    let first = at(a)?;
                    if let SourceMap::Pixels { frames } = &product.locations {
                        sample.check_pose_drawing(
                            doc,
                            pose,
                            &frames[first.frame.ok_or("missing frame")?],
                        )?;
                    }
                    let distance = Vec3::from(first.position).distance(Vec3::from(at(b)?.position));
                    if distance < closest.0 {
                        closest = (distance, i, pose.resolved.clone().ok_or("unresolved clip")?);
                    }
                }
                let (distance, i, clip) = closest;
                let sample = &samples[i];
                let edits = if clip == *action {
                    angle_edits(doc, &self.rep, action, sample.time_ms, search)?
                } else {
                    Vec::new()
                };
                let mut evidence = json!(sample);
                evidence["clip"] = json!(clip);
                evidence["minimum_sampled"] = json!(distance);
                evidence["other"] = json!(b);
                evidence["samples"] = json!(samples);
                test(
                    "marker_separation",
                    &a.part,
                    nonnegative(*minimum)? - distance,
                    evidence,
                    edits,
                )
            }
        }
    }
}
