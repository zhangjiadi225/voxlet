use std::path::Path;

use voxlet_compiler::{
    load_asset_pack, validate_asset_pack, validate_world_bundle, validate_world_spatial,
};
use voxlet_format::VoxletLimits;

use super::{is_asset_pack_target, load_or_compile_world};

pub fn run(args: &[String]) -> Result<(), String> {
    let mut target: Option<&str> = None;
    let mut strict_spatial = false;

    for arg in args {
        match arg.as_str() {
            "--strict-spatial" => strict_spatial = true,
            other if !other.starts_with('-') => target = Some(other),
            other => return Err(format!("unknown option '{other}'")),
        }
    }

    let target = target.ok_or("missing <pack.json | pack.vxpack | scene.json | bundle.vxc>")?;
    let path = Path::new(target);
    if let Some((kind, root)) = super::video::manifest(path) {
        kind.validate(root)?;
        println!("OK: {} passed media validation.", path.display());
        return Ok(());
    }
    let limits = VoxletLimits::default();

    if is_asset_pack_target(path)? {
        let pack = load_asset_pack(path, &limits).map_err(|e| e.to_string())?;
        let report = validate_asset_pack(&pack, &limits);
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

