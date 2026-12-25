use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::json;
use voxlet_compiler::{
    auto_depth_layers_from_image, depth_map_layers_from_image, dissect_layers_to_pack,
    dissect_sprite_stack_to_pack, export_layer_normal_maps, run_depth_sidecar,
    run_matting_sidecar, LayerSpec,
};

use super::{compile_scene_dir_to_vxc, TempWorkDir};

static MATTING_TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

struct TempPngGuard(PathBuf);

impl Drop for TempPngGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn preprocess_with_matting(
    matting_cmd: &str,
    src_path: &Path,
    bg_tolerance: f32,
) -> Result<(TempPngGuard, f32), String> {
    let matted = run_matting_sidecar(matting_cmd, src_path).map_err(|e| e.to_string())?;
    let has_alpha = matted.pixels().any(|p| p[3] < 250);
    let seq = MATTING_TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let temp_path = std::env::temp_dir().join(format!(
        "voxlet-layers-matting-{}-{seq}.png",
        std::process::id()
    ));
    matted
        .save(&temp_path)
        .map_err(|e| format!("failed saving matted temp image '{}': {e}", temp_path.display()))?;
    let eff_tol = if has_alpha { 0.0 } else { bg_tolerance };
    Ok((TempPngGuard(temp_path), eff_tol))
}

pub fn run(args: &[String]) -> Result<(), String> {
    let mut id = "layered".to_string();
    let mut out_pack: Option<PathBuf> = None;
    let mut out_scene: Option<PathBuf> = None;
    let mut out_vxc: Option<PathBuf> = None;
    let mut as_json = false;
    let mut from_image: Option<PathBuf> = None;
    let mut auto_layers: usize = 3;
    let mut bg_tolerance: f32 = 38.0;
    let mut layers: Vec<LayerSpec> = Vec::new();
    let mut matting_cmd: Option<String> = None;
    let mut depth_cmd: Option<String> = None;
    let mut stack_slices: Vec<PathBuf> = Vec::new();
    let mut slice_spacing: f32 = 1.0;
    let mut world_width: f32 = 20.0;
    let mut export_normal_map = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--id" => {
                i += 1;
                id = args.get(i).ok_or("missing --id")?.to_string();
            }
            "--out-pack" => {
                i += 1;
                out_pack = Some(PathBuf::from(args.get(i).ok_or("missing --out-pack")?));
            }
            "--out-scene" => {
                i += 1;
                out_scene = Some(PathBuf::from(args.get(i).ok_or("missing --out-scene")?));
            }
            "--out-vxc" | "-o" => {
                i += 1;
                out_vxc = Some(PathBuf::from(
                    args.get(i).ok_or("missing --out-vxc <bundle.vxc>")?,
                ));
            }
            "--json" => {
                as_json = true;
            }
            "--from-image" => {
                i += 1;
                from_image = Some(PathBuf::from(args.get(i).ok_or("missing --from-image")?));
            }
            "--auto-layers" => {
                i += 1;
                auto_layers = args
                    .get(i)
                    .ok_or("missing --auto-layers")?
                    .parse()
                    .map_err(|_| "invalid --auto-layers")?;
            }
            "--bg-tolerance" => {
                i += 1;
                bg_tolerance = args
                    .get(i)
                    .ok_or("missing --bg-tolerance")?
                    .parse()
                    .map_err(|_| "invalid --bg-tolerance")?;
            }
            "--matting-cmd" => {
                i += 1;
                matting_cmd = Some(
                    args.get(i)
                        .ok_or("missing --matting-cmd <cmd>")?
                        .to_string(),
                );
            }
            "--depth-cmd" => {
                i += 1;
                depth_cmd = Some(
                    args.get(i)
                        .ok_or("missing --depth-cmd <cmd>")?
                        .to_string(),
                );
            }
            "--stack-slices" => {
                i += 1;
                let spec = args
                    .get(i)
                    .ok_or("missing --stack-slices <a.png,b.png,...>")?;
                for raw in spec.split(',') {
                    let trimmed = raw.trim();
                    if !trimmed.is_empty() {
                        stack_slices.push(PathBuf::from(trimmed));
                    }
                }
            }
            "--slice-spacing" => {
                i += 1;
                let v: f32 = args
                    .get(i)
                    .ok_or("missing --slice-spacing <f32>")?
                    .parse()
                    .map_err(|_| "invalid --slice-spacing")?;
                if !v.is_finite() || v <= 0.0 {
                    return Err("--slice-spacing must be a positive finite number".into());
                }
                slice_spacing = v;
            }
            "--world-width" => {
                i += 1;
                let v: f32 = args
                    .get(i)
                    .ok_or("missing --world-width <f32>")?
                    .parse()
                    .map_err(|_| "invalid --world-width")?;
                if !v.is_finite() || v <= 0.0 {
                    return Err("--world-width must be a positive finite number".into());
                }
                world_width = v;
            }
            "--export-normal-map" => {
                export_normal_map = true;
            }
            "--layer" => {
                i += 1;
                let spec = args
                    .get(i)
                    .ok_or("missing --layer name:path:y:z:h[:sway]")?;
                let parts: Vec<&str> = spec.split(':').collect();
                if parts.len() < 5 {
                    return Err(format!(
                        "invalid --layer '{spec}', expected name:path:y:z:h[:sway]"
                    ));
                }
                layers.push(LayerSpec {
                    name: parts[0].into(),
                    image_path: parts[1].into(),
                    y_depth: parts[2].parse().map_err(|_| "invalid layer y")?,
                    z_base: parts[3].parse().map_err(|_| "invalid layer z")?,
                    height_voxels: parts[4].parse().map_err(|_| "invalid layer height")?,
                    roll_sway_rad: parts
                        .get(5)
                        .and_then(|s| s.parse().ok())
                        .unwrap_or(0.0),
                });
            }
            other => return Err(format!("unknown option '{other}'")),
        }
        i += 1;
    }

    if out_vxc.is_none() && (out_pack.is_none() || out_scene.is_none()) {
        return Err("pass --out-vxc <bundle.vxc> (one-step) or both --out-pack <dir> and --out-scene <dir>".into());
    }
    let _temp_work = if out_pack.is_none() || out_scene.is_none() {
        Some(TempWorkDir::new("dissect-layers")?)
    } else {
        None
    };
    let pack_dir = out_pack
        .clone()
        .unwrap_or_else(|| _temp_work.as_ref().unwrap().0.join("pack"));
    let scene_dir = out_scene
        .clone()
        .unwrap_or_else(|| _temp_work.as_ref().unwrap().0.join("scene"));

    let emit_result = |mode: &str, count: usize, normal_note: &str| -> Result<(), String> {
        let vxc_bytes = if let Some(vxc_path) = out_vxc.as_deref() {
            let (_, len) = compile_scene_dir_to_vxc(&scene_dir, vxc_path)?;
            Some(len)
        } else {
            None
        };
        if as_json {
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({
                    "ok": true,
                    "id": id,
                    "mode": mode,
                    "layer_count": count,
                    "out_pack": out_pack.as_ref().map(|p| p.display().to_string()),
                    "out_scene": out_scene.as_ref().map(|p| p.display().to_string()),
                    "out_vxc": out_vxc.as_ref().map(|p| p.display().to_string()),
                    "vxc_bytes": vxc_bytes,
                }))
                .map_err(|e| e.to_string())?
            );
        } else if let Some(vxc_path) = out_vxc.as_deref() {
            println!(
                "Dissected {} 2.5D {} layers -> {} ({:.1} KB .vxc){}",
                count,
                mode,
                vxc_path.display(),
                vxc_bytes.unwrap_or(0) as f64 / 1024.0,
                normal_note
            );
        } else {
            println!(
                "Dissected {} 2.5D {} layers -> {} & {}{}",
                count,
                mode,
                pack_dir.display(),
                scene_dir.display(),
                normal_note
            );
        }
        Ok(())
    };

    if !stack_slices.is_empty() {
        let mut guards: Vec<TempPngGuard> = Vec::new();
        let mut eff_slices: Vec<PathBuf> = Vec::with_capacity(stack_slices.len());
        let mut eff_bg_tol = bg_tolerance;
        if let Some(mcmd) = matting_cmd.as_deref() {
            let mut all_have_alpha = true;
            for slice in &stack_slices {
                let (guard, tol) = preprocess_with_matting(mcmd, slice, bg_tolerance)?;
                if tol > 0.0 {
                    all_have_alpha = false;
                }
                eff_slices.push(guard.0.clone());
                guards.push(guard);
            }
            if all_have_alpha {
                eff_bg_tol = 0.0;
            }
        } else {
            eff_slices = stack_slices;
        }

        dissect_sprite_stack_to_pack(
            &id,
            &eff_slices,
            slice_spacing,
            world_width,
            &pack_dir,
            &scene_dir,
            eff_bg_tol,
        )
        .map_err(|e| e.to_string())?;
        drop(guards);

        let normal_note = if export_normal_map {
            let n = export_layer_normal_maps(&pack_dir.join("cards"), 2.0)
                .map_err(|e| e.to_string())?;
            format!(" (+ {n} normal maps)")
        } else {
            String::new()
        };
        return emit_result("sprite-stack", eff_slices.len(), &normal_note);
    }

    if let Some(img_path) = from_image {
        let (matting_guard, eff_bg_tol) = if let Some(mcmd) = matting_cmd.as_deref() {
            let (guard, tol) = preprocess_with_matting(mcmd, &img_path, bg_tolerance)?;
            (Some(guard), tol)
        } else {
            (None, bg_tolerance)
        };
        let effective_img = matting_guard
            .as_ref()
            .map(|g| g.0.as_path())
            .unwrap_or(img_path.as_path());

        let bands = if let Some(dcmd) = depth_cmd.as_deref() {
            let depth_img = run_depth_sidecar(dcmd, &img_path).map_err(|e| e.to_string())?;
            depth_map_layers_from_image(effective_img, &depth_img, auto_layers, eff_bg_tol)
                .map_err(|e| e.to_string())?
        } else {
            auto_depth_layers_from_image(effective_img, auto_layers, eff_bg_tol)
                .map_err(|e| e.to_string())?
        };
        drop(matting_guard);

        let cards_dir = pack_dir.join("cards");
        fs::create_dir_all(&cards_dir)
            .map_err(|e| format!("failed to create '{}': {e}", cards_dir.display()))?;

        // Reconstruct cropped full height: for every band, bh / ((24 - z_base) / 24) <= h
        // with equality attained by whichever band reaches y = 0.
        let full_h = bands
            .iter()
            .map(|(_, band_img, _, z_base)| {
                let frac = ((24.0 - *z_base) / 24.0).max(0.05);
                band_img.height() as f32 / frac
            })
            .fold(1.0f32, f32::max);

        let mut generated = Vec::with_capacity(bands.len());
        for (idx, (name, band_img, y_depth, z_base)) in bands.into_iter().enumerate() {
            let out_png = cards_dir.join(format!("{name}.png"));
            band_img
                .save(&out_png)
                .map_err(|e| format!("failed to save '{}': {e}", out_png.display()))?;
            let height_voxels = (band_img.height() as f32 / full_h) * 24.0;
            generated.push(LayerSpec {
                name,
                image_path: out_png.display().to_string(),
                y_depth,
                z_base,
                height_voxels,
                roll_sway_rad: 0.02 + 0.012 * idx as f32,
            });
        }

        dissect_layers_to_pack(&id, &generated, &pack_dir, &scene_dir, 0.0)
            .map_err(|e| e.to_string())?;
        let normal_note = if export_normal_map {
            let n = export_layer_normal_maps(&cards_dir, 2.0).map_err(|e| e.to_string())?;
            format!(" (+ {n} normal maps)")
        } else {
            String::new()
        };
        let mode = if depth_cmd.is_some() {
            "depth-map"
        } else {
            "auto-depth"
        };
        return emit_result(mode, generated.len(), &normal_note);
    }

    if depth_cmd.is_some() {
        return Err("--depth-cmd requires --from-image <path>".into());
    }
    if layers.is_empty() {
        return Err("at least one --layer, --from-image, or --stack-slices is required".into());
    }

    let mut guards: Vec<TempPngGuard> = Vec::new();
    let mut eff_bg_tol = bg_tolerance;
    if let Some(mcmd) = matting_cmd.as_deref() {
        let mut all_have_alpha = true;
        for layer in &mut layers {
            let (guard, tol) =
                preprocess_with_matting(mcmd, Path::new(&layer.image_path), bg_tolerance)?;
            if tol > 0.0 {
                all_have_alpha = false;
            }
            layer.image_path = guard.0.display().to_string();
            guards.push(guard);
        }
        if all_have_alpha {
            eff_bg_tol = 0.0;
        }
    }

    dissect_layers_to_pack(&id, &layers, &pack_dir, &scene_dir, eff_bg_tol)
        .map_err(|e| e.to_string())?;
    drop(guards);

    let normal_note = if export_normal_map {
        let n = export_layer_normal_maps(&pack_dir.join("cards"), 2.0)
            .map_err(|e| e.to_string())?;
        format!(" (+ {n} normal maps)")
    } else {
        String::new()
    };
    emit_result("true-color", layers.len(), &normal_note)
}

