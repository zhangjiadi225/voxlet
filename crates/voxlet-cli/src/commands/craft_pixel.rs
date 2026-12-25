use std::fs;
use std::path::PathBuf;
use std::time::Instant;

use serde_json::json;
use voxlet_compiler::{
    craft_pixel_grid_to_pack, craft_pixel_grid_to_vxc, load_pixel_grid_recipe,
};

pub fn run(args: &[String]) -> Result<(), String> {
    let mut recipe_path: Option<PathBuf> = None;
    let mut out_pack: Option<PathBuf> = None;
    let mut out_scene: Option<PathBuf> = None;
    let mut out_vxc: Option<PathBuf> = None;
    let mut id_override: Option<String> = None;
    let mut as_json = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--out-pack" => {
                i += 1;
                out_pack = Some(PathBuf::from(
                    args.get(i).ok_or("missing --out-pack <dir>")?,
                ));
            }
            "--out-scene" => {
                i += 1;
                out_scene = Some(PathBuf::from(
                    args.get(i).ok_or("missing --out-scene <dir>")?,
                ));
            }
            "--out-vxc" | "-o" => {
                i += 1;
                out_vxc = Some(PathBuf::from(
                    args.get(i).ok_or("missing --out-vxc <bundle.vxc>")?,
                ));
            }
            "--id" => {
                i += 1;
                id_override = Some(args.get(i).ok_or("missing --id <name>")?.to_string());
            }
            "--json" => {
                as_json = true;
            }
            other if !other.starts_with('-') => {
                recipe_path = Some(PathBuf::from(other));
            }
            other => return Err(format!("unknown option '{other}'")),
        }
        i += 1;
    }

    let path = recipe_path.ok_or(
        "missing <recipe.json> path (usage: voxlet craft-pixel <recipe.json> [--out-pack <dir> --out-scene <dir> --out-vxc <bundle.vxc> --id <name>])",
    )?;
    if out_pack.is_none() && out_vxc.is_none() {
        return Err("at least one of --out-pack <dir> or --out-vxc <bundle.vxc> is required".into());
    }

    let t0 = Instant::now();
    let mut recipe = load_pixel_grid_recipe(&path).map_err(|e| e.to_string())?;
    if let Some(id) = id_override {
        recipe.id = id;
    }

    let rep = if let Some(pack_dir) = out_pack.as_deref() {
        craft_pixel_grid_to_pack(&recipe, pack_dir, out_scene.as_deref())
            .map_err(|e| e.to_string())?
    } else {
        let (vxc_bytes, rep) = craft_pixel_grid_to_vxc(&recipe).map_err(|e| e.to_string())?;
        let vxc_path = out_vxc.as_ref().unwrap();
        if let Some(parent) = vxc_path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
        }
        fs::write(vxc_path, &vxc_bytes).map_err(|e| e.to_string())?;
        let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
        if as_json {
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({
                    "ok": true,
                    "id": recipe.id,
                    "out_vxc": vxc_path.display().to_string(),
                    "vxc_bytes": vxc_bytes.len(),
                    "frame_count": rep.frame_count,
                    "frame_size": rep.frame_size,
                    "clip_ids": rep.clip_ids,
                    "elapsed_ms": elapsed_ms,
                }))
                .map_err(|e| e.to_string())?
            );
        } else {
            println!(
                "Crafted L0 pixel sprite '{}' -> {} ({:.1} KB .vxc, {} frames {}x{}, clips: [{}]) in {:.1} ms",
                recipe.id,
                vxc_path.display(),
                vxc_bytes.len() as f64 / 1024.0,
                rep.frame_count,
                rep.frame_size[0],
                rep.frame_size[1],
                rep.clip_ids.join(", "),
                elapsed_ms
            );
        }
        return Ok(());
    };

    let mut vxc_bytes_len = None;
    if let Some(vxc_path) = out_vxc.as_deref() {
        let (vxc_bytes, _) = craft_pixel_grid_to_vxc(&recipe).map_err(|e| e.to_string())?;
        if let Some(parent) = vxc_path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
        }
        fs::write(vxc_path, &vxc_bytes).map_err(|e| e.to_string())?;
        vxc_bytes_len = Some(vxc_bytes.len());
    }

    let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
    if as_json {
        println!(
            "{}",
            serde_json::to_string_pretty(&json!({
                "ok": true,
                "id": recipe.id,
                "out_pack": out_pack.as_ref().map(|p| p.display().to_string()),
                "out_scene": out_scene.as_ref().map(|p| p.display().to_string()),
                "out_vxc": out_vxc.as_ref().map(|p| p.display().to_string()),
                "vxc_bytes": vxc_bytes_len,
                "frame_count": rep.frame_count,
                "frame_size": rep.frame_size,
                "clip_ids": rep.clip_ids,
                "elapsed_ms": elapsed_ms,
            }))
            .map_err(|e| e.to_string())?
        );
    } else {
        println!(
            "Crafted L0 pixel sprite '{}' -> {} ({} frames {}x{}, clips: [{}]) in {:.1} ms",
            recipe.id,
            out_pack.as_ref().unwrap().display(),
            rep.frame_count,
            rep.frame_size[0],
            rep.frame_size[1],
            rep.clip_ids.join(", "),
            elapsed_ms
        );
    }
    Ok(())
}
