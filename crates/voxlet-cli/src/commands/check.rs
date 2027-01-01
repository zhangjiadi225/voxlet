use std::path::Path;

use serde_json::json;
use voxlet_compiler::{
    load_asset_pack, validate_asset_pack, validate_world_bundle, validate_world_spatial,
};
use voxlet_format::VoxletLimits;

use super::{is_asset_pack_target, load_or_compile_world};

pub fn run(args: &[String]) -> Result<(), String> {
    let mut target: Option<&str> = None;
    let mut strict_spatial = false;
    let mut as_json = false;

    for arg in args {
        match arg.as_str() {
            "--strict-spatial" => strict_spatial = true,
            "--json" => as_json = true,
            other if !other.starts_with('-') => target = Some(other),
            other => return Err(format!("unknown option '{other}'")),
        }
    }

    let target = target.ok_or("missing <pack.json | pack.vxpack | scene.json | bundle.vxc>")?;
    let path = Path::new(target);
    if path
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("vxrig"))
    {
        if strict_spatial {
            return Err("--strict-spatial is not supported for .vxrig particle rigs".into());
        }
        let rig = super::rig_live::load(path)?;
        let size = rig.size();
        let channels = rig.channels().len();
        let parts = rig.parts().len().saturating_sub(1);
        if as_json {
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({
                    "ok": true,
                    "kind": "particle_rig",
                    "target": path.display().to_string(),
                    "asset": rig.asset(),
                    "size": size,
                    "channels": channels,
                    "parts": parts,
                    "errors": [],
                    "warnings": [],
                }))
                .map_err(|e| e.to_string())?
            );
        } else {
            println!(
                "OK: Particle Rig '{}' ({}x{}, channels={}, parts={}) passed validation.",
                rig.asset(),
                size[0],
                size[1],
                channels,
                parts
            );
        }
        return Ok(());
    }
    if let Some((kind, root)) = super::video::manifest(path) {
        kind.validate(root)?;
        if as_json {
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({
                    "ok": true,
                    "kind": "media",
                    "target": path.display().to_string(),
                    "errors": [],
                    "warnings": [],
                }))
                .map_err(|e| e.to_string())?
            );
        } else {
            println!("OK: {} passed media validation.", path.display());
        }
        return Ok(());
    }
    let limits = VoxletLimits::default();

    if is_asset_pack_target(path)? {
        let pack = load_asset_pack(path, &limits).map_err(|e| e.to_string())?;
        let report = validate_asset_pack(&pack, &limits);
        if as_json {
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({
                    "ok": report.is_valid(),
                    "kind": "asset_pack",
                    "target": path.display().to_string(),
                    "id": pack.meta.id,
                    "version": pack.meta.version,
                    "errors": report.errors,
                    "warnings": report.warnings,
                    "stats": {
                        "bricks": pack.bricks.len(),
                        "cards": pack.cards.len(),
                        "surfels": pack.surfels.len(),
                        "rigs": pack.rigs.len(),
                    }
                }))
                .map_err(|e| e.to_string())?
            );
            if !report.is_valid() {
                return Err(format!("check failed ({} errors)", report.errors.len()));
            }
            return Ok(());
        }
        for w in &report.warnings {
            println!("WARN: {w}");
        }
        if !report.is_valid() {
            for err in &report.errors {
                eprintln!("ERROR: {err}");
            }
            return Err(format!("check failed ({} errors)", report.errors.len()));
        }
        println!(
            "OK: Asset Pack '{}' v{} passed all structural, IK/loop-continuity, and VoxletLimits checks (bricks={}, cards={}, surfels={}, rigs={}).",
            pack.meta.id,
            pack.meta.version,
            pack.bricks.len(),
            pack.cards.len(),
            pack.surfels.len(),
            pack.rigs.len()
        );
        return Ok(());
    }

    let bundle = load_or_compile_world(target)?;
    let mut report = validate_world_bundle(&bundle, &limits);
    let spatial_report = validate_world_spatial(&bundle, strict_spatial);
    report.warnings.extend(spatial_report.warnings);
    report.errors.extend(spatial_report.errors);
    if as_json {
        println!(
            "{}",
            serde_json::to_string_pretty(&json!({
                "ok": report.is_valid(),
                "kind": "scene",
                "target": path.display().to_string(),
                "id": bundle.meta.id,
                "strict_spatial": strict_spatial,
                "errors": report.errors,
                "warnings": report.warnings,
                "stats": {
                    "chunks": bundle.chunks.len(),
                    "bricks": bundle.bricks.len(),
                    "cards": bundle.cards.len(),
                    "surfels": bundle.surfels.len(),
                    "actors": bundle.actors.len(),
                }
            }))
            .map_err(|e| e.to_string())?
        );
        if !report.is_valid() {
            return Err(format!("check failed ({} errors)", report.errors.len()));
        }
        return Ok(());
    }
    for w in &report.warnings {
        println!("WARN: {w}");
    }
    if !report.is_valid() {
        for err in &report.errors {
            eprintln!("ERROR: {err}");
        }
        return Err(format!("check failed ({} errors)", report.errors.len()));
    }
    println!(
        "OK: Scene '{}' passed all structural, IK/loop-continuity, and VoxletLimits checks (chunks={}, bricks={}, surfels={}, actors={}).",
        bundle.meta.id,
        bundle.chunks.len(),
        bundle.bricks.len(),
        bundle.surfels.len(),
        bundle.actors.len()
    );
    Ok(())
}
