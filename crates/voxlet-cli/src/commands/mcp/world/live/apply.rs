//! Commit only on the MCP request thread, after all fallible checks.
//! An inverse contains just the actor rows or point records changed here.
use super::{Loaded, McpSession};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use voxlet_authoring::{
    repository::{PreparedEdit, WorldPaint},
    scene::Instance,
};
use voxlet_format::{SceneActorSpec, VoxletWorldBundle};
use voxlet_gpu::VoxletGpuRenderer;
use voxlet_sim::VoxletSimulation;

type Rows = BTreeMap<String, (Instance, SceneActorSpec)>;
type Words = Vec<(usize, [u32; 4])>;
type Surfaces = BTreeMap<usize, Words>;

struct ActorUndo {
    updates: Rows,
    remove: BTreeSet<String>,
}

pub(in crate::commands::mcp::world) struct Undo {
    roster: Option<ActorUndo>,
    prior: Surfaces,
    // The source operation log is ordered even when multiple strokes collapse
    // to a single GPU word. The full log must be replayed for a guarded trial.
    pub(super) strokes: Vec<WorldPaint>,
}

pub(super) fn commit(
    session: &mut McpSession,
    prepared: Option<&mut PreparedEdit>,
) -> Result<Value, String> {
    let loaded = session.world.as_mut().ok_or("missing mounted cast")?;
    let bundle = session.bundle.as_mut().ok_or("missing bundle")?;
    let sim = session.sim.as_mut().ok_or("missing simulation")?;
    if bundle
        .actors
        .iter()
        .map(|a| &a.id)
        .ne(sim.bundle.actors.iter().map(|a| &a.id))
        || bundle.actors.len() != loaded.cast.actors.len()
        || bundle
            .actors
            .iter()
            .any(|a| !loaded.cast.actors.contains_key(&a.id))
    {
        return Err("resident cast changed, reload the world".into());
    }
    let renderer = session.renderer.as_mut();
    let mut report = json!({});
    if let Some(step) = prepared {
        let mut prior = changes(bundle, step)?;
        let roster_changed = !step.updates.is_empty() || !step.remove_actors.is_empty();
        if prior.is_empty() && !roster_changed {
            return Err("paint would leave every sample unchanged".into());
        }
        paint(bundle, sim, renderer, &mut prior, &mut report)?;
        // The renderer can still reject a plan. Change the roster only after
        // every surface passed and no further fallible operations remain.
        let roster = roster_changed.then(|| {
            actors(
                loaded,
                bundle,
                sim,
                &step.updates,
                &step.remove_actors,
                &mut report,
            )
        });
        loaded.history.push(Undo {
            roster,
            prior,
            strokes: step.paint.drain(..).map(|p| p.stroke).collect(),
        });
    } else {
        let last = loaded
            .history
            .last_mut()
            .ok_or("no applied edits to undo")?;
        paint(bundle, sim, renderer, &mut last.prior, &mut report)?;
        if let Some(roster) = loaded.history.pop().unwrap().roster {
            actors(
                loaded,
                bundle,
                sim,
                &roster.updates,
                &roster.remove,
                &mut report,
            );
        }
    }
    session.generation = session.generation.wrapping_add(1);
    report["generation"] = json!(session.generation);
    report["depth"] = json!(loaded.history.len());
    report["preview"] = json!(!loaded.history.is_empty());
    Ok(report)
}

fn actors(
    loaded: &mut Loaded,
    bundle: &mut VoxletWorldBundle,
    sim: &mut VoxletSimulation,
    updates: &Rows,
    remove: &BTreeSet<String>,
    report: &mut Value,
) -> ActorUndo {
    let mut reset = BTreeSet::new();
    let mut old = Rows::new();
    let mut added = BTreeSet::new();
    bundle.actors.retain(|spec| {
        if remove.contains(&spec.id) || updates.contains_key(&spec.id) {
            let actor = loaded.cast.actors.remove(&spec.id).expect("resident actor");
            old.insert(spec.id.clone(), (actor, spec.clone()));
            false
        } else {
            true
        }
    });
    for (id, (actor, spec)) in updates {
        if let Some((prev, _)) = old.get(id) {
            if prev.asset != actor.asset
                || prev.action != actor.action
                || prev.phase_ms != actor.phase_ms
                || prev.sync_group != actor.sync_group
                || prev.equipment != actor.equipment
            {
                reset.insert(id.clone());
            }
        } else {
            added.insert(id.clone());
            reset.insert(id.clone());
        }
        loaded.cast.actors.insert(id.clone(), actor.clone());
        bundle.actors.push(spec.clone());
    }
    bundle.actors.sort_by(|l, r| l.id.cmp(&r.id));
    // Geometry and compiled rigs remain in place across roster-only changes.
    sim.reconcile_actor_specs(bundle.actors.clone(), &reset);
    report["actors"] = json!(bundle.actors.len());
    report["reset_actors"] = json!(reset);
    report["removed"] = json!(remove);
    report["point_bytes"] = json!(report["surface_upload"]["point_bytes"]
        .as_u64()
        .unwrap_or(0));
    ActorUndo {
        updates: old,
        remove: added,
    }
}

fn changes(bundle: &VoxletWorldBundle, step: &PreparedEdit) -> Result<Surfaces, String> {
    let mut changes = Surfaces::new();
    for stroke in &step.paint {
        let points = &bundle
            .surfels
            .get(stroke.surface)
            .ok_or("missing surface")?
            .points;
        let words = changes.entry(stroke.surface).or_default();
        words.reserve(stroke.points.len());
        for &i in &stroke.points {
            let word = *points.get(i).ok_or("stale paint target")?;
            words.push((i, stroke.stroke.paint(word)));
        }
    }
    changes.retain(|&surface, words| {
        // Paint replaces the complete material. Stable sorting keeps request
        // order for overlaps, so the last stroke wins and undo saves one word.
        words.sort_by_key(|&(i, _)| i);
        words.dedup_by(|later, earlier| {
            if later.0 != earlier.0 {
                return false;
            }
            earlier.1 = later.1;
            true
        });
        words.retain(|&(i, word)| bundle.surfels[surface].points[i] != word);
        !words.is_empty()
    });
    Ok(changes)
}

fn swap_words(bundle: &mut VoxletWorldBundle, changes: &mut Surfaces) {
    for (&surface, words) in changes {
        let points = &mut bundle.surfels[surface].points;
        for (i, word) in words {
            std::mem::swap(&mut points[*i], word);
        }
    }
}

fn paint(
    bundle: &mut VoxletWorldBundle,
    sim: &mut VoxletSimulation,
    renderer: Option<&mut VoxletGpuRenderer>,
    changes: &mut Surfaces,
    report: &mut Value,
) -> Result<(), String> {
    if changes.is_empty() {
        return Ok(());
    }
    for (&surface, words) in changes.iter() {
        let target = bundle.surfels.get(surface).ok_or("missing paint asset")?;
        let playback = sim
            .bundle
            .surfels
            .get(surface)
            .ok_or("missing playback asset")?;
        if target.id != playback.id
            || target.points.len() != playback.points.len()
            || words
                .iter()
                .any(|(i, _)| *i >= target.points.len() || target.points[*i] != playback.points[*i])
        {
            return Err("stale paint target".into());
        }
    }
    // Swap only the touched words. This same operation puts both the bundle
    // and its undo record back if a fallback upload fails validation.
    swap_words(bundle, changes);
    let upload = renderer
        .map(|r| {
            let patches = changes
                .iter()
                .map(|(&surface, words)| (surface, &bundle.surfels[surface], words.as_slice()));
            r.try_patch_surface_batch(patches)
                .map_or_else(|| r.try_upload_editable_report(bundle), Ok)
        })
        .transpose();
    let upload = match upload {
        Ok(stats) => stats,
        Err(e) => {
            swap_words(bundle, changes);
            return Err(format!("GPU upload rejected: {e}"));
        }
    };
    for (&surface, words) in changes.iter() {
        let target = &bundle.surfels[surface].points;
        let playback = &mut sim.bundle.surfels[surface].points;
        for &(i, _) in words {
            playback[i] = target[i];
        }
    }
    report["painted"] = json!(changes.values().map(Vec::len).sum::<usize>());
    report["surface_upload"] = json!(upload);
    Ok(())
}
