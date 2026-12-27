//! Loading a saved cast is explicit. Authoring and approval never implicitly
//! replace a running scene, and a rejected upload leaves its cursor intact.
use super::{tool_text_ok, McpSession, VoxletSimulation};
use serde_json::{json, Value};
use std::{collections::BTreeSet, path::Path};
use voxlet_authoring::{repository::SceneView, scene::Cast};

pub(super) struct Loaded {
    id: String,
    cast: Cast,
}

pub(super) fn load(session: &mut McpSession, path: &str, args: &Value) -> Result<Value, String> {
    let view = SceneView::open(Path::new(path), None)?;
    let next = Loaded {
        id: view.base_scene_id.clone(),
        cast: view.scene().stage.cast.clone(),
    };
    let bundle = view.into_world();
    let mut reset = BTreeSet::new();
    let refresh = args.get("base_scene_id").is_some();
    if refresh {
        let old = session.world.as_ref().ok_or("no mounted world")?;
        if args["base_scene_id"].as_str() != Some(old.id.as_str())
            || session.source_path.as_deref() != Some(path)
            || old.cast.id != next.cast.id
            || session.sim.is_none()
        {
            return Err("stale world or different scene directory".into());
        }
        for (id, actor) in &next.cast.actors {
            let unchanged = old.cast.actors.get(id).is_some_and(|prev| {
                prev.asset == actor.asset
                    && prev.action == actor.action
                    && prev.phase_ms == actor.phase_ms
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
    let reused = session
        .renderer
        .as_mut()
        .map(|renderer| renderer.try_upload_editable(&bundle))
        .transpose()
        .map_err(|e| format!("GPU upload rejected: {e}"))?;
    if let Some(sim) = session.sim.as_mut().filter(|_| refresh) {
        sim.reconcile_cast(bundle.clone(), &reset);
    } else {
        session.sim = Some(VoxletSimulation::new(bundle.clone()));
    }
    let result = tool_text_ok(
        json!({"id":bundle.meta.id,"scene_id":next.id,"actors":bundle.actors.len(),"reused_gpu_surfaces":reused,"refresh":refresh,"reset_actors":reset}),
    );
    session.generation = session.generation.wrapping_add(1);
    session.source_path = Some(path.to_owned());
    session.world = Some(next);
    session.bundle = Some(bundle);
    Ok(result)
}

#[cfg(test)]
mod tests;
