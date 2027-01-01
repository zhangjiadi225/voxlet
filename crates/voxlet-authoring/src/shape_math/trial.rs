//! Expand compact author inputs on the same immutable base. The regular guarded
//! transaction owns all locking, compilation, trial history and approval.
use super::{deform, form, loft, source, warp, Task};
mod scope;
#[cfg(test)]
mod tests;
use crate::guard::Mutation;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use voxlet_compiler::entity::{Change, Document, DrawingChange, DrawingEdit};
use voxlet_compiler::pipelines::surface::Shape;
use voxlet_format::VoxletLimits;

/// The audit stores a small per-task explanation, not the solver's entire
/// measured cloud. Mutations are still the authoritative replay payload.
pub(crate) struct Expansion {
    pub changes: Vec<Mutation>,
    pub summary: Vec<Value>,
    pub(crate) form_traces: Vec<form::FormTrace>,
}

fn is_coverage_task(task: &Task) -> bool {
    matches!(
        task,
        Task::Form { input } if matches!(input.target, Some(form::Binding::Coverage(_)))
    )
}

fn evict_optional_trace(
    tasks: &[Task],
    form_traces: &mut Vec<form::FormTrace>,
    trace_bytes: &mut usize,
) -> bool {
    let Some(pos) = form_traces
        .iter()
        .rposition(|trace| !tasks.get(trace.mutation()).is_some_and(is_coverage_task))
    else {
        return false;
    };
    let dropped = form_traces.remove(pos);
    *trace_bytes = trace_bytes.saturating_sub(dropped.byte_cost());
    true
}

fn loft_evidence(evidence: &Value) -> Value {
    let mut first = BTreeMap::new();
    let mut counts = BTreeMap::<&str, usize>::new();
    for warning in evidence["warnings"].as_array().into_iter().flatten() {
        if let Some(kind) = warning["kind"].as_str() {
            first.entry(kind).or_insert(warning);
            *counts.entry(kind).or_default() += 1;
        }
    }
    json!({"kind":"loft","topology_id":evidence["topology_id"],"points":evidence["points"],
        "warnings_by_kind":counts,"first_by_kind":first})
}

fn deformation_evidence(evidence: &Value) -> Value {
    let mut report = json!({"kind":"deform"});
    for key in [
        "selected",
        "segments",
        "deltas",
        "sampling",
        "max_midpoint_errors",
        "max_sampled_errors",
        "sampled_error_witnesses",
        "max_sampled_turn_deg",
        "unsafe_point_segments",
        "error_basis",
        "min_linear_determinant",
        "min_relative_volume",
        "minimum_normal_length",
        "minimum_normal_alignment",
        "worst_tangent_aspect",
        "edge_guard",
        "targets",
    ] {
        if let Some(value) = evidence.get(key) {
            report[key] = value.clone();
        }
    }
    report
}

/// Reject impossible batches before solving even the first loft. Count only
/// known costs here. Primitive sampling and stroke visibility stay compiler-owned.
/// Leave the remaining bytes for generated drawings and sparse morphs.
fn preflight_lofts(doc: &Document, tasks: &[Task]) -> Result<usize, String> {
    let limits = VoxletLimits::default();
    // Every retained point has a fixed-width ID, position, normal and radius.
    // This platform-independent lower bound includes inactive attachments and
    // all representations. It does not estimate container or solver peak memory.
    const POINT_BYTES: usize = "l0000000000000000.00000.000".len() + 7 * 4;
    let mut remaining = limits.max_uncompressed_bytes;
    let mut patches = BTreeSet::new();
    let mut parts = BTreeMap::new();
    for (i, task) in tasks.iter().enumerate() {
        let Task::Loft {
            input,
            attach: Some(attach),
        } = task
        else {
            continue;
        };
        let key = (attach.rep.as_str(), attach.part.as_str());
        if !patches.insert((key, attach.patch.as_str())) {
            return Err(format!("shape task {i}: repeated patch {}", attach.patch));
        }
        let count = loft::point_count(input)?;
        remaining = count
            .checked_mul(POINT_BYTES)
            .and_then(|bytes| remaining.checked_sub(bytes))
            .ok_or("combined loft points exceed the workspace budget")?;
        *parts.entry(key).or_insert(0usize) += count;
    }
    if parts.is_empty() {
        return Ok(remaining);
    }
    let inactive = doc.inactive_parts(&Default::default())?;
    let mut frames = BTreeMap::new();
    for ((rep, part), count) in parts {
        let model = source::surface(doc, rep, part)?;
        // Node::sample reserves every explicit source point before erasure.
        let named: usize = model.nodes[part].source_point_counts().values().sum();
        if count > limits.max_surfel_points_per_asset.saturating_sub(named) {
            return Err(format!(
                "{rep}/{part}: combined lofts exceed the part point budget"
            ));
        }
        if inactive.contains(part) {
            continue;
        }
        let available = frames.entry(rep).or_insert_with(|| {
            let visible: usize = model
                .nodes
                .iter()
                .filter(|(id, _)| !inactive.contains(id.as_str()))
                .flat_map(|(_, node)| node.patches.values())
                .filter_map(|patch| match &patch.shape {
                    Shape::Points { points } if patch.strokes.is_empty() => Some(points.len()),
                    _ => None,
                })
                .sum();
            limits.max_surfel_points_per_frame.saturating_sub(visible)
        });
        *available = available
            .checked_sub(count)
            .ok_or_else(|| format!("{rep}: combined lofts exceed the frame point budget"))?;
    }
    Ok(remaining)
}

pub(crate) fn expand(doc: &Document, revision: &str, tasks: &[Task]) -> Result<Expansion, String> {
    if tasks.is_empty() {
        return Err("shape_trial requires at least one shape task".into());
    }
    let mut remaining = preflight_lofts(doc, tasks)?;
    let mut targets = BTreeSet::new();
    let mut drivers = BTreeSet::new();
    let mut beats = BTreeSet::new();
    // Only named, disjoint source IDs can share a patch. Any implicit
    // selection owns the whole patch, regardless of task ordering.
    let mut patches = BTreeMap::new();
    let morph_reps: BTreeSet<_> = tasks
        .iter()
        .filter_map(|task| match task {
            Task::Deform { input } => Some(&input.target.rep),
            _ => None,
        })
        .collect();
    let mut changes = Vec::new();
    let mut summary = Vec::with_capacity(tasks.len());
    let mut form_traces: Vec<form::FormTrace> = Vec::new();
    let mut trace_bytes = 0usize;
    for (i, task) in tasks.iter().enumerate() {
        let mut new_trace = None;
        let mutation = match task {
            Task::Form { input } => {
                match input.target.as_ref().ok_or("form trial requires a target")? {
                    form::Binding::Drawing(d) | form::Binding::Coverage(d) => {
                        if !beats.insert((d.rep.clone(), d.part.clone(), voxlet_compiler::entity::REST.into(), 0)) {
                            return Err(format!("shape task {i} would rewrite the same drawing beat"));
                        }
                    }
                    form::Binding::Surface(s) => {
                        let t = &s.source;
                        if morph_reps.contains(&t.rep) {
                            return Err(format!("shape task {i}: stage rest changes before deriving morphs on that representation"));
                        }
                        let reserved = patches.entry((&t.rep, &t.part, &t.patch))
                            .or_insert_with(|| Some(BTreeSet::new()));
                        let overlap = match (&t.region, reserved.as_mut()) {
                            (source::Region::Points { ids }, Some(seen)) =>
                                ids.iter().any(|id| !seen.insert(id)),
                            (_, Some(seen)) if seen.is_empty() => {
                                *reserved = None;
                                false
                            }
                            _ => true,
                        };
                        if overlap {
                            return Err(format!("shape task {i}: repeated form patch {}",t.patch));
                        }
                    }
                }
                let candidate = input
                    .propose_with_trace(doc, revision, &mut remaining, Some((i, &mut new_trace)))
                    .map_err(|e| format!("shape task {i}: {e}"))?;
                summary.push(json!({"kind":"form","source":candidate.evidence["source"]}));
                candidate.mutation
            }
            Task::Deform { input } if input.name.is_some() => {
                let candidate = deform::solve(input, doc, revision, &changes, &mut remaining)
                    .map_err(|e| format!("shape task {i}: {e}"))?;
                summary.push(deformation_evidence(&candidate.evidence));
                candidate.mutation
            }
            Task::Loft {
                input,
                attach: Some(attach),
            } => {
                let candidate = attach.propose(input, doc)?;
                summary.push(loft_evidence(&candidate.evidence));
                candidate.mutation
            }
            Task::Warp { input } if input.drawing.is_some() => {
                let solved = warp::solve_document(input, doc)?;
                let drawing = solved.drawing.ok_or("missing drawing proposal")?;
                let worst = solved.deformation.iter().enumerate().min_by(|a, b| {
                    a.1.minimum_linear_area_ratio.total_cmp(&b.1.minimum_linear_area_ratio)
                });
                summary.push(json!({
                    "kind": "warp", "beats": drawing.beats, "origin": drawing.origin, "size": drawing.size,
                    "components": solved.component_fits.len(), "weighting": solved.weighting,
                    "regularized_edges": solved.regularized_edges, "linear_contact": solved.linear_contact,
                    "last_linear_residual": solved.last_linear_residual,
                    "worst_linear_triangle": worst.map(|(index, t)| json!({
                        "triangle": index, "area_ratio": t.minimum_linear_area_ratio, "t": t.minimum_at
                    }))
                }));
                for beat in drawing.beats {
                    let d = &drawing.dependency;
                    if !beats.insert((d.rep.clone(), d.part.clone(), d.action.clone(), beat)) {
                        return Err(format!(
                            "shape task {i} would rewrite the same drawing beat"
                        ));
                    }
                }
                drawing.mutation
            }
            _ => {
                return Err(format!(
                    "shape task {i} needs form.target, deform.name, warp.drawing or loft attach"
                ))
            }
        }
        .ok_or_else(|| format!("shape task {i} would make no change"))?;
        for op in &mutation.ops {
            match &op.change {
                Change::EditDrawing(DrawingEdit {
                    change: DrawingChange::Replace { drawing },
                    ..
                }) => {
                    // A tile may be shared in the final document. Each replay
                    // operation still owns its own encoded string.
                    super::charge_edit_bytes(&mut remaining, drawing.png.len())
                        .map_err(|e| format!("shape task {i}: {e}"))?;
                }
                Change::UpsertMorphTarget { name, .. }
                    if !targets.insert((mutation.rep.clone(), name.clone())) =>
                {
                    return Err(format!("shape task {i}: repeated morph target {name}"));
                }
                Change::UpsertDriver { driver_id, .. } if !drivers.insert(driver_id.clone()) => {
                    return Err(format!("shape task {i}: repeated driver {driver_id}"));
                }
                _ => {}
            }
        }
        // Optional non-coverage form traces share leftover workspace budget without
        // rejecting valid trials. Evicting from the tail keeps earlier evidence in
        // increasing ordinal order; explicit coverage traces are required and fail
        // expansion rather than silently losing provenance.
        while trace_bytes > remaining {
            if !evict_optional_trace(tasks, &mut form_traces, &mut trace_bytes) {
                return Err(format!(
                    "shape task {i}: form coverage trace exceeds the workspace budget"
                ));
            }
        }
        if is_coverage_task(task) {
            let trace =
                new_trace.ok_or_else(|| format!("shape task {i}: form coverage trace missing"))?;
            let cost = trace.byte_cost();
            while cost > remaining - trace_bytes {
                if !evict_optional_trace(tasks, &mut form_traces, &mut trace_bytes) {
                    return Err(format!(
                        "shape task {i}: form coverage trace exceeds the workspace budget"
                    ));
                }
            }
            trace_bytes += cost;
            form_traces.push(trace);
        } else if let Some(trace) = new_trace {
            let cost = trace.byte_cost();
            if cost <= remaining - trace_bytes {
                trace_bytes += cost;
                form_traces.push(trace);
            }
        }
        changes.push(mutation);
    }
    for (i, (task, entry)) in tasks.iter().zip(&mut summary).enumerate() {
        entry["scope"] = scope::describe(task, doc)?;
        if let Task::Deform { input } = task {
            if let Some(report) = deform::combined(input, doc, revision, &changes, i)
                .map_err(|e| format!("shape task {i}: {e}"))?
            {
                entry["combined_edge_guard"] = report;
            }
        }
    }
    Ok(Expansion {
        changes,
        summary,
        form_traces,
    })
}
