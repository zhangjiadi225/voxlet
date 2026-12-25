use std::path::Path;

use voxlet_compiler::{load_asset_pack, validate_asset_pack, validate_world_bundle};
use voxlet_format::VoxletLimits;

use super::{is_asset_pack_target, load_or_compile_world};

pub fn run(args: &[String]) -> Result<(), String> {
    let target = args
        .first()
        .ok_or("missing <pack.json | pack.vxpack | scene.json | bundle.vxc>")?;
    let path = Path::new(target);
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
            "OK: Asset Pack '{}' v{} passed all structural, IK/loop-continuity, and VoxletLimits checks (bricks={}, cards={}, rigs={}).",
            pack.meta.id,
            pack.meta.version,
            pack.bricks.len(),
            pack.cards.len(),
            pack.rigs.len()
        );
        return Ok(());
    }

    let bundle = load_or_compile_world(target)?;
    let report = validate_world_bundle(&bundle, &limits);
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
        "OK: Scene '{}' passed all structural, IK/loop-continuity, and VoxletLimits checks (chunks={}, bricks={}, actors={}).",
        bundle.meta.id,
        bundle.chunks.len(),
        bundle.bricks.len(),
        bundle.actors.len()
    );
    Ok(())
}

