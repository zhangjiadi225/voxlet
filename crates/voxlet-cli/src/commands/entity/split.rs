//! Local file adapter. Portable requests use the same compiler with inline RGBA.
use image::RgbaImage;
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::Path;
use voxlet_authoring::{
    guard::Policy,
    identity::{suggest_import, ImportRegion},
    repository::Index,
};
use voxlet_compiler::{media::storage, pipelines::image::LayerInput};

#[derive(Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case", deny_unknown_fields)]
enum Create {
    Split {
        entity_id: String,
        #[serde(default)]
        license: String,
        input: LayerInput,
        policy: Option<Policy>,
        max_vxc_bytes: Option<u64>,
    },
    IdentityImport {
        entity_id: String,
        #[serde(default)]
        license: String,
        input: LayerInput,
        regions: Vec<ImportRegion>,
        policy: Option<Policy>,
        max_vxc_bytes: Option<u64>,
    },
}

fn load_local_plane(input: &LayerInput, name: &str) -> Result<RgbaImage, String> {
    let path = Path::new(name);
    let (w, h) = image::image_dimensions(path).map_err(|e| format!("{name}: {e}"))?;
    input.dimensions([w, h])?;
    storage::load_rgba8(path).map_err(|e| format!("{name}: {e}"))
}

pub(super) fn create(root: &Path, request: Value) -> Result<Value, String> {
    let (mode, split, identity_import, policy, max_vxc_bytes) =
        match serde_json::from_value::<Create>(request).map_err(|e| e.to_string())? {
            Create::Split {
                entity_id,
                license,
                input,
                policy,
                max_vxc_bytes,
            } => {
                let split =
                    input.import(entity_id, license, |name| load_local_plane(&input, name))?;
                ("split", split, None, policy, max_vxc_bytes)
            }
            Create::IdentityImport {
                entity_id,
                license,
                input,
                regions,
                policy,
                max_vxc_bytes,
            } => {
                let imported = input
                    .import_identity(entity_id, license, |name| load_local_plane(&input, name))?;
                // Validate regions before creating the project directory or writing artifacts.
                let identity_import = suggest_import(&imported, &regions)?;
                (
                    "identity_import",
                    imported.into_split(),
                    Some(identity_import),
                    policy,
                    max_vxc_bytes,
                )
            }
        };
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
    let mut response = json!({
        "mode": mode,
        "revision": split.candidate.revision()?,
        "build": index.build,
        "warnings": warnings,
        "vxc_bytes": bytes,
        "canvas": split.canvas,
        "source_point_counts": split.source_point_counts(),
        "partial_alpha": split.partial_alpha,
        "visual_review": index.repository.policy.visual_review
    });
    if let Some(identity_import) = identity_import {
        response["identity_import"] = identity_import;
    }
    Ok(response)
}
