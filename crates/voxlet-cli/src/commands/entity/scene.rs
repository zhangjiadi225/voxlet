use serde::Deserialize;
use serde_json::{json, Value};
use std::path::Path;
use voxlet_authoring::{
    repository::{ScenePreview, SceneView},
    scene::{Cast, Inspection, Perform},
};
use voxlet_compiler::media::storage;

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
        json!({"mode":command.mode,"output":command.output,"scene_id":id,"acceptance_verified":cast.acceptance.is_some(),"selected":selected,"cast":cast}),
    )
}

pub(super) fn query(root: &Path, mut request: Value) -> Result<Value, String> {
    let preview: Option<ScenePreview> = request
        .as_object_mut()
        .and_then(|r| r.remove("preview"))
        .map(serde_json::from_value)
        .transpose()
        .map_err(|e| format!("invalid scene preview: {e}"))?;
    let view = SceneView::open(root, preview.as_ref())?;
    let base_id = view.base_scene_id.clone();
    let mut result = if request["op"] == "scene_render" {
        super::review::compare(root, view, request)?
    } else {
        inspect(&view, request)?
    };
    if let Some(preview) = preview {
        result["preview"] = json!(preview);
        result["published"] = json!(false);
    } else {
        result["scene_id"] = json!(base_id);
    }
    Ok(result)
}

fn inspect(view: &SceneView, request: Value) -> Result<Value, String> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Read {
        #[serde(rename = "op")]
        _op: String,
        #[serde(default)]
        inspection: Option<Inspection>,
    }
    let read: Read = serde_json::from_value(request).map_err(|e| e.to_string())?;
    view.inspect(read.inspection)
}
