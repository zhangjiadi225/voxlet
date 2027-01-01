//! Compile user inputs and optionally replace the active scene after successful validation.

use std::{fs, path::Path};

use super::{recipe, tool_error, tool_text_ok, McpSession};
use crate::commands::{
    bake_mesh::{editable_report, inspect_or_copy},
    load_or_compile_world,
    render_qa::evaluate_sprite_qa,
    write_once,
};
use serde_json::{json, Value};
use voxlet_compiler::pipelines::mesh::AuthoringMesh;
use voxlet_compiler::{
    bake_mesh_assets, convert_glb_bytes_to_vxc_with_representation, convert_image_bytes_to_vxc,
    craft_pixel_grid_to_vxc, dissect_spritesheet_to_pack, parse_clip_specs, BakeAnimOptions,
    DissectSpriteOptions, ImageConvertOptions, MeshRepresentation, PixelDownscaleMode,
    PixelGridRecipe, PixelizeConfig,
};
use voxlet_format::{VoxletLimits, VoxletWorldBundle};

pub(super) fn call_convert_asset(session: &mut McpSession, args: &Value) -> Value {
    let input_path = match args.get("input_path").and_then(Value::as_str) {
        Some(p) if !p.trim().is_empty() => Path::new(p),
        _ => return tool_error("missing required string argument 'input_path'"),
    };
    let inspect = match args.get("inspect_editable") {
        None => false,
        Some(Value::Bool(flag)) => *flag,
        _ => return tool_error("inspect_editable must be a boolean"),
    };
    let editable_out = match args.get("editable_out") {
        None => None,
        Some(Value::String(dir)) if !dir.trim().is_empty() => Some(Path::new(dir)),
        _ => return tool_error("editable_out must be a nonempty project directory"),
    };
    let ext = input_path
        .extension()
        .and_then(|s| s.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    let mesh = matches!(ext.as_str(), "glb" | "vrm" | "obj");
    if (inspect || editable_out.is_some()) && !mesh {
        return tool_error("editable import requires a .glb, .vrm or .obj mesh");
    }
    let selection = match args
        .get("static_parts")
        .map(|v| serde_json::from_value(v.clone()))
        .transpose()
    {
        Ok(value) => value,
        Err(e) => return tool_error(format!("invalid static_parts: {e}")),
    };
    if selection.is_some() && !matches!(ext.as_str(), "glb" | "vrm") {
        return tool_error("static_parts requires a .glb or .vrm file");
    }
    let standalone = inspect || selection.is_some();
    if standalone
        && args.as_object().is_some_and(|fields| {
            fields.keys().any(|k| {
                !matches!(
                    k.as_str(),
                    "input_path" | "id" | "resolution" | "inspect_editable" | "static_parts"
                ) && (inspect || k != "editable_out")
            })
        })
    {
        return tool_error("inspect_editable is read-only. For static_parts use only input_path, id, resolution and inspect_editable or editable_out");
    }
    if !inspect && selection.is_some() && editable_out.is_none() {
        return tool_error("static_parts needs inspect_editable or an editable_out directory");
    }
    if selection.is_some()
        && args
            .get("resolution")
            .is_some_and(|v| !v.as_u64().is_some_and(|r| (16..=384).contains(&r)))
    {
        return tool_error("resolution must be an integer from 16 to 384");
    }
    let output = match args.get("out_vxc_path").and_then(Value::as_str) {
        Some(p) if !p.trim().is_empty() => Some(Path::new(p)),
        None if standalone => None,
        _ => return tool_error("missing required string argument 'out_vxc_path'"),
    };
    let load_into_session = args
        .get("load_into_session")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    let bytes = match fs::read(input_path) {
        Ok(b) => b,
        Err(e) => return tool_error(format!("failed reading '{}': {e}", input_path.display())),
    };

    let default_id = input_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("converted_asset");
    let id = args
        .get("id")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(default_id)
        .to_string();

    let resolution = args
        .get("resolution")
        .and_then(Value::as_u64)
        .unwrap_or(256)
        .clamp(16, 384) as u16;
    let load_mesh = || {
        if ext == "obj" {
            AuthoringMesh::from_file(input_path)
        } else {
            AuthoringMesh::from_bytes(&bytes, &input_path.display().to_string())
        }
        .map_err(|e| e.to_string())
    };
    let Some(out_vxc_path) = output else {
        return match load_mesh()
            .and_then(|mesh| inspect_or_copy(&id, mesh, resolution, None, selection, editable_out))
        {
            Ok(mut report) => {
                report["input_path"] = json!(input_path);
                tool_text_ok(report)
            }
            Err(e) => tool_error(e),
        };
    };
    if editable_out.is_some_and(|dir| out_vxc_path.starts_with(dir)) {
        return tool_error("keep out_vxc_path separate from the editable project directory");
    }
    if let Some(parent) = out_vxc_path.parent() {
        if !parent.as_os_str().is_empty() {
            if let Err(e) = fs::create_dir_all(parent) {
                return tool_error(format!(
                    "failed creating output directory '{}': {e}",
                    parent.display()
                ));
            }
        }
    }

    if mesh {
        let rep = match args
            .get("representation")
            .and_then(Value::as_str)
            .unwrap_or("sparse_voxel")
        {
            "sparse_voxel" | "sparse-voxel" => MeshRepresentation::SparseVoxel,
            "surfel" => MeshRepresentation::Surfel,
            other => {
                return tool_error(format!(
                    "invalid representation '{other}' (expected sparse_voxel|surfel)"
                ));
            }
        };
        let surfel_outline = args
            .get("surfel_outline")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let retarget_presets = args
            .get("retarget_presets")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let attach_modular_sockets = args
            .get("attach_modular_sockets")
            .and_then(Value::as_bool)
            .unwrap_or(false);

        let (vxc_bytes, dims, active_voxels, occupancy_pct) =
            if ext == "obj" || attach_modular_sockets {
                let anim_opts = BakeAnimOptions {
                    representation: rep,
                    surfel_outline,
                    retarget_presets,
                    attach_modular_sockets,
                    ..BakeAnimOptions::default()
                };
                let (_, compiled, report) =
                    match bake_mesh_assets(input_path, &id, resolution, &anim_opts) {
                        Ok(result) => result,
                        Err(e) => return tool_error(format!("3D mesh bake failed: {e}")),
                    };
                if let Err(e) = compiled.validate_limits(&VoxletLimits::default()) {
                    return tool_error(format!("invalid baked scene: {e}"));
                }
                let encoded = match compiled.encode_vxc() {
                    Ok(b) => b,
                    Err(e) => return tool_error(format!("failed encoding .vxc: {e}")),
                };
                (
                    encoded,
                    report.brick_dims,
                    report.active_voxels,
                    report.occupancy_ratio * 100.0,
                )
            } else {
                let (encoded, report) = match convert_glb_bytes_to_vxc_with_representation(
                    &bytes,
                    &id,
                    resolution,
                    rep,
                    surfel_outline,
                    retarget_presets,
                ) {
                    Ok(res) => res,
                    Err(e) => return tool_error(format!("GLB/VRM conversion failed: {e}")),
                };
                (
                    encoded,
                    report.dims,
                    report.active_voxels,
                    report.occupancy_pct,
                )
            };

        let editable = if let Some(dir) = editable_out {
            // As for pixel recipes, never overwrite a handed-off file. An
            // identical playback retry is safe and still checks the project.
            if let Err(e) = write_once(out_vxc_path, &vxc_bytes) {
                return tool_error(e);
            }
            match load_mesh()
                .and_then(|mesh| editable_report(&id, &mesh, resolution, None, Some(dir)))
            {
                Ok(status) => Some(status),
                Err(e) => {
                    return tool_error(format!(
                        "playback retained at '{}', editable import failed: {e}",
                        out_vxc_path.display()
                    ))
                }
            }
        } else if let Err(e) = fs::write(out_vxc_path, &vxc_bytes) {
            return tool_error(format!("failed writing '{}': {e}", out_vxc_path.display()));
        } else {
            None
        };
        if load_into_session {
            if let Err(error) = session.load_converted(&vxc_bytes, out_vxc_path) {
                return tool_error(error);
            }
        }
        let mut payload = json!({
            "kind": if rep == MeshRepresentation::Surfel { "surfel" } else { "mesh" },
            "representation": if rep == MeshRepresentation::Surfel { "surfel" } else { "sparse_voxel" },
            "surfel_outline": surfel_outline,
            "retarget_presets": retarget_presets,
            "attach_modular_sockets": attach_modular_sockets,
            "loaded": load_into_session,
            "id": id,
            "out_vxc_path": out_vxc_path.display().to_string(),
            "dims": dims,
            "active_voxels": active_voxels,
            "occupancy_pct": occupancy_pct,
            "vxc_bytes": vxc_bytes.len()
        });
        if let Some(status) = editable {
            payload["input_path"] = json!(input_path);
            payload["editable"] = status;
            payload["playback_only_options"] = json!({
                "representation":payload["representation"], "surfel_outline":surfel_outline,
                "retarget_presets":retarget_presets, "attach_modular_sockets":attach_modular_sockets
            });
        }
        tool_text_ok(payload)
    } else if args.get("grid").is_some()
        || args
            .get("auto_slice")
            .and_then(Value::as_bool)
            .unwrap_or(false)
    {
        let grid = match args.get("grid").and_then(Value::as_str) {
            Some(g) => {
                let parts: Vec<&str> = g.split(['x', 'X']).collect();
                if parts.len() != 2 {
                    return tool_error(format!(
                        "invalid grid '{g}' (expected 'COLSxROWS', e.g. '4x2')"
                    ));
                }
                let cols = parts[0]
                    .trim()
                    .parse::<u32>()
                    .map_err(|_| format!("invalid grid cols in '{g}'"));
                let rows = parts[1]
                    .trim()
                    .parse::<u32>()
                    .map_err(|_| format!("invalid grid rows in '{g}'"));
                match (cols, rows) {
                    (Ok(c), Ok(r)) if c > 0 && r > 0 => Some((c, r)),
                    _ => return tool_error(format!("invalid grid '{g}'")),
                }
            }
            None => None,
        };
        let clips = match args.get("clips").and_then(Value::as_str) {
            Some(s) if !s.trim().is_empty() => match parse_clip_specs(s) {
                Ok(c) => c,
                Err(e) => return tool_error(format!("invalid clips '{s}': {e}")),
            },
            _ => Vec::new(),
        };
        let tmp_dir =
            std::env::temp_dir().join(format!("voxlet_mcp_sheet_{}_{}", std::process::id(), id));
        let pack_dir = tmp_dir.join("pack");
        let scene_dir = tmp_dir.join("scene");
        let opts = DissectSpriteOptions {
            id: id.clone(),
            grid,
            auto_slice: args
                .get("auto_slice")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            target_height: args
                .get("target_height")
                .and_then(Value::as_u64)
                .unwrap_or(128)
                .max(8) as u32,
            clips,
            fps: args
                .get("fps")
                .and_then(Value::as_f64)
                .unwrap_or(6.0)
                .max(0.5) as f32,
            bg_tolerance: args
                .get("bg_tolerance")
                .and_then(Value::as_f64)
                .unwrap_or(38.0)
                .max(0.0) as f32,
            ..DissectSpriteOptions::default()
        };
        let rep = match dissect_spritesheet_to_pack(
            input_path,
            &pack_dir,
            Some(scene_dir.as_path()),
            &opts,
        ) {
            Ok(r) => r,
            Err(e) => {
                let _ = fs::remove_dir_all(&tmp_dir);
                return tool_error(format!("spritesheet dissection failed: {e}"));
            }
        };
        let scene_path = scene_dir.join("scene.json");
        let compiled = match load_or_compile_world(&scene_path.display().to_string()) {
            Ok(b) => b,
            Err(e) => {
                let _ = fs::remove_dir_all(&tmp_dir);
                return tool_error(format!("failed compiling spritesheet scene: {e}"));
            }
        };
        let _ = fs::remove_dir_all(&tmp_dir);
        let vxc_bytes = match compiled.encode_vxc() {
            Ok(b) => b,
            Err(e) => return tool_error(format!("failed encoding spritesheet .vxc: {e}")),
        };
        if let Err(e) = fs::write(out_vxc_path, &vxc_bytes) {
            return tool_error(format!("failed writing '{}': {e}", out_vxc_path.display()));
        }
        if load_into_session {
            if let Err(error) =
                session.replace_scene(compiled, Some(out_vxc_path.display().to_string()))
            {
                return tool_error(format!(
                    "saved '{}' but could not load it. {error}",
                    out_vxc_path.display()
                ));
            }
        }
        tool_text_ok(json!({
            "kind": "spritesheet",
            "loaded": load_into_session,
            "id": id,
            "out_vxc_path": out_vxc_path.display().to_string(),
            "frame_count": rep.frame_count,
            "frame_size": rep.frame_size,
            "clips": rep.clip_ids,
            "vxc_bytes": vxc_bytes.len()
        }))
    } else {
        let mode = match args
            .get("mode")
            .and_then(Value::as_str)
            .unwrap_or("contrast")
        {
            "contrast" => PixelDownscaleMode::Contrast,
            "lanczos" => PixelDownscaleMode::Lanczos,
            "nearest" => PixelDownscaleMode::Nearest,
            "center" => PixelDownscaleMode::Center,
            other => {
                return tool_error(format!(
                    "invalid pixelize mode '{other}' (expected contrast|lanczos|nearest|center)"
                ));
            }
        };
        let mut opts = ImageConvertOptions {
            id: id.clone(),
            pixelize: PixelizeConfig {
                mode,
                ..PixelizeConfig::default()
            },
            ..ImageConvertOptions::default()
        };
        if let Some(th) = args.get("target_height").and_then(Value::as_u64) {
            opts.pixelize.target_height = Some(th.max(8) as u32);
        }
        if let Some(oe) = args.get("outline_expand").and_then(Value::as_f64) {
            opts.pixelize.outline_expand = (oe as f32).clamp(0.0, 1.0);
        }
        if let Some(pc) = args.get("palette_colors").and_then(Value::as_u64) {
            opts.pixelize.palette_colors = Some(pc.clamp(2, 256) as u16);
        }
        if let Some(ds) = args.get("dither_strength").and_then(Value::as_f64) {
            opts.pixelize.dither_strength = (ds as f32).clamp(0.0, 1.0);
        }
        if let Some(bt) = args.get("bg_tolerance").and_then(Value::as_f64) {
            opts.pixelize.bg_tolerance = (bt as f32).max(0.0);
        }

        let (vxc_bytes, report) = match convert_image_bytes_to_vxc(&bytes, &opts) {
            Ok(res) => res,
            Err(e) => return tool_error(format!("image conversion failed: {e}")),
        };
        if let Err(e) = fs::write(out_vxc_path, &vxc_bytes) {
            return tool_error(format!("failed writing '{}': {e}", out_vxc_path.display()));
        }
        if load_into_session {
            if let Err(error) = session.load_converted(&vxc_bytes, out_vxc_path) {
                return tool_error(error);
            }
        }
        tool_text_ok(json!({
            "kind": "sprite",
            "loaded": load_into_session,
            "id": id,
            "out_vxc_path": out_vxc_path.display().to_string(),
            "width": report.width,
            "height": report.height,
            "opaque_pixels": report.opaque_pixels,
            "vxc_bytes": report.vxc_bytes
        }))
    }
}

pub(super) fn call_craft_pixel(session: &mut McpSession, args: &Value) -> Value {
    if args.get("read_recipe_path").is_some() {
        return recipe::read(args).map_or_else(tool_error, tool_text_ok);
    }
    let recipe: PixelGridRecipe = match serde_json::from_value(args.clone()) {
        Ok(r) => r,
        Err(e) => return tool_error(format!("invalid pixel-grid recipe: {e}")),
    };
    let out_vxc_path = args.get("out_vxc_path").and_then(Value::as_str);
    let load_into_session = args
        .get("load_into_session")
        .and_then(Value::as_bool)
        .unwrap_or(true);

    let (vxc_bytes, rep) = match craft_pixel_grid_to_vxc(&recipe) {
        Ok(res) => res,
        Err(e) => return tool_error(format!("craft_pixel failed: {e}")),
    };
    let bundle = match VoxletWorldBundle::decode_vxc(&vxc_bytes, &VoxletLimits::default()) {
        Ok(b) => b,
        Err(e) => return tool_error(format!("failed decoding compiled .vxc: {e}")),
    };
    if let Some(path) = args.get("out_recipe_path") {
        if let Err(e) = recipe::save(path, &recipe, args.get("out_vxc_path"), &vxc_bytes) {
            return tool_error(e);
        }
    } else if let Some(path_str) = out_vxc_path {
        let p = Path::new(path_str);
        if let Some(parent) = p.parent() {
            if !parent.as_os_str().is_empty() {
                if let Err(e) = fs::create_dir_all(parent) {
                    return tool_error(format!("failed creating '{}': {e}", parent.display()));
                }
            }
        }
        if let Err(e) = fs::write(p, &vxc_bytes) {
            return tool_error(format!("failed writing '{}': {e}", p.display()));
        }
    }

    let sprite_qa = evaluate_sprite_qa(&bundle);
    if load_into_session {
        let source = out_vxc_path
            .map(str::to_string)
            .unwrap_or_else(|| format!("memory://craft-pixel/{}", recipe.id));
        if let Err(error) = session.replace_scene(bundle, Some(source.clone())) {
            return tool_error(format!(
                "compiled '{source}' but could not load it. {error}"
            ));
        }
    }

    tool_text_ok(json!({
        "kind": "pixel_grid",
        "id": recipe.id,
        "out_recipe_path": args.get("out_recipe_path"),
        "out_vxc_path": out_vxc_path,
        "loaded": load_into_session,
        "frame_count": rep.frame_count,
        "frame_size": rep.frame_size,
        "clip_ids": rep.clip_ids,
        "vxc_bytes": vxc_bytes.len(),
        "sprite_qa": sprite_qa
    }))
}
