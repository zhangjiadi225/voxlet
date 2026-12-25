use serde::Deserialize;
use serde_json::{json, Value};
use std::path::Path;
use voxlet_authoring::scene::{Cast, Inspection, Scene, Selection};
use voxlet_compiler::media::storage;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Perform {
    selection: Selection,
    action: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Compose {
    mode: String,
    output: String,
    cast: Cast,
    #[serde(default)]
    perform: Option<Perform>,
}

pub(super) fn compose(library: &Path, request: Value) -> Result<Value, String> {
    let command: Compose = serde_json::from_value(request).map_err(|e| e.to_string())?;
    let dest = storage::local_path(library, &command.output).map_err(|e| e.to_string())?;
    let mut scene = command.cast.resolve(library)?;
    let selected = command
        .perform
        .map(|p| scene.perform(&p.selection, &p.action))
        .transpose()?;
    let cast = scene.stage.cast.clone();
    let id = scene.save(&dest)?;
    Ok(
        json!({"mode":command.mode,"output":command.output,"scene_id":id,"selected":selected,"cast":cast}),
    )
}

pub(super) fn inspect(path: &Path, request: Value) -> Result<Value, String> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Read {
        #[serde(rename = "op")]
        _op: String,
        #[serde(default)]
        inspection: Inspection,
    }
    let read: Read = serde_json::from_value(request).map_err(|e| e.to_string())?;
    Scene::open(path)?.inspect(&read.inspection)
}
