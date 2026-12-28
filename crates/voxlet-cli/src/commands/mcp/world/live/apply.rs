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

pub(in crate::commands::mcp::world) enum Undo {
    Actors {
        updates: Rows,
        remove: BTreeSet<String>,
    },
    Paint {
        stroke: WorldPaint,
        surface: usize,
        points: Words,
    },
}

pub(super) fn commit(
    session: &mut McpSession,
    prepared: Option<&PreparedEdit>,
) -> Result<Value, String> {
    let loaded = session.world.as_mut().ok_or("missing mounted cast")?;
    let bundle = session.bundle.as_mut().ok_or("missing bundle")?;
    let sim = session.sim.as_mut().ok_or("missing simulation")?;
    if bundle.actors.len() != loaded.cast.actors.len()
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
        let inverse = match step {
            PreparedEdit::Actors {
                updates,
                remove_actors,
            } => actors(loaded, bundle, sim, updates, remove_actors, &mut report),
            PreparedEdit::Paint {
                stroke,
                surface,
                points,
            } => {
                let asset = bundle.surfels.get(*surface).ok_or("missing surface")?;
                let changes = points
                    .iter()
                    .map(|&i| {
                        asset
                            .points
                            .get(i)
                            .map(|p| (i, stroke.paint(*p)))
                            .ok_or("stale paint target")
                    })
                    .collect::<Result<Words, _>>()?;
                let points = paint(bundle, sim, renderer, *surface, &changes, &mut report)?;
                Undo::Paint {
                    stroke: stroke.clone(),
                    surface: *surface,
                    points,
                }
            }
        };
        loaded.history.push(inverse);
    } else {
        let undo = loaded.history.pop().ok_or("no applied edits to undo")?;
        match &undo {
            Undo::Actors { updates, remove } => {
                actors(loaded, bundle, sim, updates, remove, &mut report);
            }
            Undo::Paint {
                surface, points, ..
            } => {
                if let Err(err) = paint(bundle, sim, renderer, *surface, points, &mut report) {
                    loaded.history.push(undo);
                    return Err(err);
                }
            }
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
) -> Undo {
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
    *report =
        json!({"actors":bundle.actors.len(),"reset_actors":reset,"removed":remove,"point_bytes":0});
    Undo::Actors {
        updates: old,
        remove: added,
    }
}

fn paint(
    bundle: &mut VoxletWorldBundle,
    sim: &mut VoxletSimulation,
    renderer: Option<&mut VoxletGpuRenderer>,
    surface: usize,
    changes: &Words,
    report: &mut Value,
) -> Result<Words, String> {
    let target = bundle
        .surfels
        .get_mut(surface)
        .ok_or("missing paint asset")?;
    let playback = sim
        .bundle
        .surfels
        .get_mut(surface)
        .ok_or("missing playback asset")?;
    if target.id != playback.id
        || target.points.len() != playback.points.len()
        || changes
            .iter()
            .any(|(i, _)| *i >= target.points.len() || target.points[*i] != playback.points[*i])
    {
        return Err("stale paint target".into());
    }
    let mut prior = Vec::new();
    for &(i, word) in changes {
        if word != target.points[i] {
            prior.push((i, std::mem::replace(&mut target.points[i], word)));
        }
    }
    if prior.is_empty() {
        return Err("paint would leave every sample unchanged".into());
    }
    let upload = match renderer
        .map(|r| {
            r.try_patch_surface_materials(surface, &bundle.surfels[surface], &prior)
                .map_or_else(|| r.try_upload_editable_report(bundle), Ok)
        })
        .transpose()
    {
        Ok(stats) => stats,
        Err(e) => {
            for (i, word) in prior {
                bundle.surfels[surface].points[i] = word;
            }
            return Err(format!("GPU upload rejected: {e}"));
        }
    };
    for &(i, word) in changes {
        playback.points[i] = word;
    }
    *report = json!({"painted":prior.len(),"surface_upload":upload});
    Ok(prior)
}
