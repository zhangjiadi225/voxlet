//! One diagnostic per call. A CPU image never supplies an artifact approval.
use super::{operations, review};
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::Path;
use voxlet_authoring::{
    playback::Replay,
    preview::raster,
    repository::{load_product, ScenePreview, SceneView},
};
use voxlet_format::fnv1a_64;
use voxlet_gpu::DEFAULT_MAX_SURFEL_POINTS_PER_FRAME;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    op: String,
    rep: Option<String>,
    preview: Option<ScenePreview>,
    camera: Option<String>,
    actor: Option<String>,
    action: Option<String>,
    #[serde(default)]
    time_ms: u32,
    size: Option<[u32; 2]>,
    max_vxc_bytes: Option<u64>,
    max_surface_bytes: Option<u64>,
    particle_budget: Option<u32>,
}

pub(super) fn inspect(path: &Path, request: Value, draft: Option<&str>) -> Result<Value, String> {
    let q: Request = serde_json::from_value(request).map_err(|e| e.to_string())?;
    let root = if path.is_dir() {
        path
    } else {
        path.parent().unwrap_or(Path::new("."))
    };
    let is_scene = q.preview.is_some() || root.join("cast.json").is_file() && path.is_dir();
    let standalone = path.is_file() && path.file_name().is_none_or(|n| n != "entity-build.json");
    if (is_scene || standalone) && (q.rep.is_some() || draft.is_some()) {
        return Err("rep and --draft require an entity project".into());
    }
    let (world, bytes, revision) = if is_scene {
        let view = SceneView::open(root, q.preview.as_ref())?;
        let id = view.base_scene_id.clone();
        let bytes = if q.preview.is_some() {
            view.scene()
                .world
                .encode_vxc()
                .map_err(|e| e.to_string())?
                .len()
        } else {
            view.base_vxc_bytes
        };
        let world = view.into_world();
        (world, bytes, id)
    } else if standalone {
        let raw = std::fs::read(path).map_err(|e| e.to_string())?;
        let world = crate::commands::read_or_compile_world(path, &raw)?;
        let bytes = if raw.starts_with(&voxlet_format::VXC_MAGIC) {
            raw
        } else {
            world.encode_vxc().map_err(|e| e.to_string())?
        };
        (world, bytes.len(), format!("{:016x}", fnv1a_64(&bytes)))
    } else {
        let (build, _, _) = operations::read_build(root, draft)?;
        let entry = match &q.rep {
            Some(rep) => build.representations.get(rep),
            None if build.representations.len() == 1 => build.representations.values().next(),
            _ => None,
        }
        .ok_or("choose an existing representation with rep")?;
        let id = &entry
            .asset
            .as_ref()
            .ok_or("missing editable source")?
            .revision;
        (
            load_product(root, entry)?.bundle,
            entry.vxc_bytes,
            id.clone(),
        )
    };
    let mut replay = Replay::new(&world);
    if let Some(id) = q.camera {
        replay.sim.camera = world
            .camera_presets
            .iter()
            .find(|v| v.id == id)
            .ok_or("unknown camera")?
            .into();
    }
    if let Some(action) = &q.action {
        let actor = match (q.actor.as_deref(), world.actors.as_slice()) {
            (Some(id), _) => id,
            (None, [one]) => one.id.as_str(),
            _ => return Err("choose an actor for action playback".into()),
        };
        replay.play(actor, action)?;
    } else if q.actor.is_some() {
        return Err("actor requires an action".into());
    }
    let observed = replay.at_view(q.time_ms)?;
    let points = observed
        .frame
        .surfel_instances
        .iter()
        .try_fold(0usize, |n, d| {
            let asset = world
                .surfels
                .get(d.surfel_index as usize)
                .ok_or("missing particle asset")?;
            n.checked_add(asset.point_count())
                .ok_or("point count overflow")
        })?;
    let budget = q
        .particle_budget
        .unwrap_or(DEFAULT_MAX_SURFEL_POINTS_PER_FRAME);
    let mut warnings = Vec::new();
    if points > budget as usize {
        warnings.push("full detail exceeds the requested particle budget")
    }
    if q.max_vxc_bytes.is_some_and(|n| bytes as u64 > n) {
        warnings.push("scene exceeds max_vxc_bytes")
    }
    let point_bytes: usize = world
        .surfels
        .iter()
        .map(|s| std::mem::size_of_val(s.points.as_slice()))
        .sum();
    let surface_bytes: usize = world.surfels.iter().map(|s| s.estimated_vram_bytes()).sum();
    if q.max_surface_bytes
        .is_some_and(|n| surface_bytes as u64 > n)
    {
        warnings.push("particle and skin buffers exceed max_surface_bytes")
    }
    let mut result = json!({"op":q.op,"revision":revision,"time_ms":q.time_ms,"preview":q.preview,
        "vxc_bytes":bytes,"full_detail_points":points,"particle_budget":budget,"packed_point_bytes":point_bytes,"estimated_surface_bytes":surface_bytes,
        "warnings":warnings,"fps":null,"approval_evidence":false});
    if q.op == "preview_cpu" {
        let size = q.size.unwrap_or([800, 600]);
        let pixels = raster(&world, &observed, size)?;
        result["size"] = json!(size);
        result["rendering"] =
            json!("unlit CPU approximation, no effects, lighting, or post-processing");
        result["image"] = json!(review::save(
            root,
            &format!("cpu-{:016x}", fnv1a_64(&pixels)),
            size[0],
            size[1],
            &pixels,
            None
        )?);
    }
    Ok(result)
}
