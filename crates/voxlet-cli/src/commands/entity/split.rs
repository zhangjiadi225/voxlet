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
    max_vxc_bytes: Option<u64>,
}

pub(super) fn create(root: &Path, request: Value) -> Result<Value, String> {
    let Create {
        mode,
        entity_id,
        license,
        input,
        policy,
        max_vxc_bytes,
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
    let bytes = index.build.representations["dots"].vxc_bytes as u64;
    let points: usize = split
        .source_point_counts()
        .values()
        .flat_map(|group| group.values())
        .sum();
    let mut warnings = Vec::new();
    if points > voxlet_gpu::DEFAULT_MAX_SURFEL_POINTS_PER_FRAME as usize {
        warnings.push("full detail exceeds the default particle budget")
    }
    if max_vxc_bytes.is_some_and(|limit| bytes > limit) {
        warnings.push("scene exceeds max_vxc_bytes")
    }
    if bytes > u64::from(split.canvas[0]) * u64::from(split.canvas[1]) * 4 {
        warnings.push("particle scene exceeds one uncompressed RGBA canvas")
    }
    Ok(
        json!({"mode":mode,"revision":split.candidate.revision()?,"build":index.build,
        "warnings":warnings,"vxc_bytes":bytes,"canvas":split.canvas,"source_point_counts":split.source_point_counts(),"partial_alpha":split.partial_alpha,
        "visual_review":index.repository.policy.visual_review}),
    )
}
