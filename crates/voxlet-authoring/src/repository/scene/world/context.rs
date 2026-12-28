use super::{History, Scene};
use crate::{
    playback::{RecordedInputEvent, Replay},
    scene::SiteQuery,
};
use serde::Serialize;
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

impl Scene {
    pub fn world_sites(
        root: &Path,
        query: &SiteQuery,
        time_ms: u32,
        camera: Option<&str>,
    ) -> Result<Value, String> {
        let history = History::read(root)?;
        let scene = history.archive(root, history.active())?.decode()?;
        let mut answer = scene.sites(query, time_ms, camera)?;
        answer["scene_id"] = json!(history.active());
        answer["base_revision"] = json!(crate::digest(&history.revisions)?);
        Ok(answer)
    }

    /// Replay host-supplied inputs against an explicit publication. Never issue
    /// a current write token from a past or hypothetical view.
    pub fn recorded_sites(
        root: &Path,
        scene_id: &str,
        query: &SiteQuery,
        time_ms: u32,
        events: &[RecordedInputEvent],
    ) -> Result<Value, String> {
        let history = History::read(root)?;
        if !history.revisions.iter().any(|id| id == scene_id) {
            return Err("expected a published recording scene_id".into());
        }
        let scene = history.archive(root, scene_id)?.decode()?;
        let observed = Replay::new(&scene.world).replay_world_inputs_to(time_ms, events)?;
        let mut result = query.sample(&scene, &observed, scene.stage.cast.sites.iter())?;
        result["scene_id"] = json!(scene_id);
        result["replayed_inputs"] = json!(events
            .iter()
            .filter(|event| event.time_ms <= time_ms)
            .count());
        Ok(result)
    }

    /// One transition in publication order, including restores of a previous ID.
    /// This describes authored state changes, never inferred simulation events.
    pub fn world_changes(root: &Path, index: Option<usize>) -> Result<Value, String> {
        let history = History::read(root)?;
        let index = index.unwrap_or(history.revisions.len() - 1);
        if index == 0 || index >= history.revisions.len() {
            return Err("expected a published history index with a predecessor".into());
        }
        let from = &history.revisions[index - 1];
        let to = &history.revisions[index];
        let snapshot = |id: &str| -> Result<_, String> {
            let scene = history.archive(root, id)?.decode()?;
            // A first edit freezes the fitted cameras into the cast. Compare
            // effective views so this alone is not reported as camera motion.
            Ok((
                scene.stage.cast,
                crate::digest(&scene.world.camera_presets)?,
            ))
        };
        let (before, old_views) = snapshot(from)?;
        let (after, new_views) = snapshot(to)?;
        Ok(json!({"index":index,"from_scene_id":from,"to_scene_id":to,
            "actors":changes(&before.actors,&after.actors),
            "assets":changes(&before.assets,&after.assets),
            "sites":changes(&before.sites,&after.sites),
            "environment_changed":crate::digest(&before.environment)? != crate::digest(&after.environment)?,
            "cameras_changed":old_views != new_views}))
    }
}

fn changes<T: Serialize>(before: &BTreeMap<String, T>, after: &BTreeMap<String, T>) -> Value {
    let mut result = BTreeMap::new();
    for id in before.keys().chain(after.keys()).collect::<BTreeSet<_>>() {
        let pair = json!({"before":before.get(id),"after":after.get(id)});
        if pair["before"] != pair["after"] {
            result.insert(id, pair);
        }
    }
    json!(result)
}
