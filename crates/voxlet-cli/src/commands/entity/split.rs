//! Local file adapter. Portable requests use the same compiler with inline RGBA.
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::Path;
use voxlet_authoring::{guard::Policy, repository::Index};
use voxlet_compiler::{media::storage, pipelines::image::LayerInput};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Create {
    mode: String,
    entity_id: String,
    #[serde(default)]
    license: String,
    input: LayerInput,
    policy: Option<Policy>,
}

pub(super) fn create(root: &Path, request: Value) -> Result<Value, String> {
    let Create {
        mode,
        entity_id,
        license,
        input,
        policy,
    } = serde_json::from_value(request).map_err(|e| e.to_string())?;
    let split = input.import(entity_id, license, |name| {
        let path = Path::new(name);
        let (w, h) = image::image_dimensions(path).map_err(|e| format!("{name}: {e}"))?;
        input.dimensions([w, h])?;
        storage::load_rgba8(path).map_err(|e| format!("{name}: {e}"))
    })?;
    let policy = policy.unwrap_or_else(|| Policy {
        visual_review: true,
        ..Default::default()
    });
    let index = Index::create(root, &split.candidate, policy)?;
    Ok(
        json!({"mode":mode,"revision":split.candidate.revision()?,"build":index.build,
        "canvas":split.canvas,"source_point_counts":split.source_point_counts(),"partial_alpha":split.partial_alpha,
        "visual_review":index.repository.policy.visual_review}),
    )
}
