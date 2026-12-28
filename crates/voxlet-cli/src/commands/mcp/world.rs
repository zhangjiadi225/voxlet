//! Loading a saved cast is explicit. Authoring and approval never implicitly
//! replace a running scene, and a rejected update leaves its cursor intact.
mod live;
use super::{tool_text_ok, McpSession, VoxletSimulation};
pub(super) use live::{call as edit, Queue};
use serde_json::{json, Value};
use std::{collections::BTreeSet, path::Path};
use voxlet_authoring::{
    repository::LiveWorld,
    scene::{Cast, WorldRegion},
};

pub(super) struct Loaded {
    live: LiveWorld,
    history: Vec<live::Undo>,
    cast: Cast,
    region: Option<WorldRegion>,
}

impl Loaded {
    pub(super) fn dirty(&self) -> bool {
        !self.history.is_empty()
    }
}
pub(super) fn load(session: &mut McpSession, path: &str, args: &Value) -> Result<Value, String> {
    let previous = if let Some(base) = args.get("base_scene_id") {
        let old = session.world.as_ref().ok_or("no mounted world")?;
        if base.as_str() != Some(old.live.mounted().id())
            || session.source_path.as_deref() != Some(path)
            || session.sim.is_none()
        {
            return Err("stale world or different scene directory".into());
        }
        Some(old)
    } else {
        None
    };
    let region = match args.get("region") {
        Some(value) => serde_json::from_value::<Option<WorldRegion>>(value.clone())
            .map_err(|e| e.to_string())?,
        None => previous.and_then(|old| old.region.clone()),
    };
    let delta = args.get("delta");
    let (live, cast, bundle) = LiveWorld::open(
        Path::new(path),
        previous.map(|p| p.live.mounted()),
        delta,
        region.as_ref(),
    )?;
    let next = Loaded {
        live,
        history: Vec::new(),
        cast,
        region,
    };
    let mut reset = BTreeSet::new();
    let mut unloaded = Vec::new();
    let refresh = previous.is_some();
    if let Some(old) = previous {
        if old.cast.id != next.cast.id {
            return Err("different scene identity".into());
        }
        unloaded.extend(
            old.cast
                .actors
                .keys()
                .filter(|k| !next.cast.actors.contains_key(*k)),
        );
        for (id, actor) in &next.cast.actors {
            let unchanged = old.cast.actors.get(id).is_some_and(|prev| {
                prev.asset == actor.asset
                    && prev.action == actor.action
                    && prev.phase_ms == actor.phase_ms
                    && prev.sync_group == actor.sync_group
                    && prev.equipment == actor.equipment
                    && old
                        .cast
                        .assets
                        .get(&actor.asset)
                        .zip(next.cast.assets.get(&actor.asset))
                        .is_some_and(|(a, b)| {
                            a.directory == b.directory && a.rep == b.rep && a.revision == b.revision
                        })
            });
            if !unchanged {
                reset.insert(id.clone());
            }
        }
    }
    let upload = session
        .renderer
        .as_mut()
        .map(|renderer| renderer.try_upload_editable_report(&bundle))
        .transpose()
        .map_err(|e| format!("GPU upload rejected: {e}"))?;
    if let Some(sim) = session.sim.as_mut().filter(|_| refresh) {
        sim.reconcile_cast(bundle.clone(), &reset);
    } else {
        session.sim = Some(VoxletSimulation::new(bundle.clone()));
    }
    let result = tool_text_ok(json!({
        "id":bundle.meta.id, "scene_id":next.live.mounted().id(), "base_revision":next.live.mounted().revision(),
        "generation":session.generation.wrapping_add(1), "actors":bundle.actors.len(),
        "resident_surfaces":bundle.surfels.len(), "region":next.region, "unloaded_actors":unloaded,
        "reused_gpu_surfaces":upload.map(|s|s.unchanged), "surface_upload":upload,
        "refresh":refresh,"delta_applied":delta.is_some(),"reset_actors":reset,
    }));
    session.generation = session.generation.wrapping_add(1);
    session.source_path = Some(path.to_owned());
    session.jobs.invalidate();
    session.world = Some(next);
    session.bundle = Some(bundle);
    Ok(result)
}

pub(super) fn observe_sites(session: &McpSession, args: &Value) -> Result<Value, String> {
    let loaded = session
        .world
        .as_ref()
        .ok_or("load a composed scene directory first")?;
    if loaded.dirty() {
        return Err("undo or publish and refresh the live preview before observing sites".into());
    }
    let sim = session.sim.as_ref().ok_or("missing simulation")?;
    let root = session
        .source_path
        .as_deref()
        .ok_or("missing mounted directory")?;
    let filter = serde_json::from_value(args.clone()).map_err(|e| e.to_string())?;
    let mount = loaded.live.mounted();
    mount.with_current(Path::new(root), || {
        let mut result = loaded.live.observe_sites(sim, &filter)?;
        result["cursor"] = json!(sim.control_cursor(session.generation));
        result["scene_id"] = json!(mount.id());
        result["base_revision"] = json!(mount.revision());
        Ok(result)
    })
}

#[cfg(test)]
mod tests;
