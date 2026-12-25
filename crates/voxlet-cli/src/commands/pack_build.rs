use std::fs;
use std::path::PathBuf;
use std::time::Instant;

use voxlet_compiler::{load_asset_pack, validate_asset_pack};
use voxlet_format::VoxletLimits;

pub fn run(args: &[String]) -> Result<(), String> {
    let mut source: Option<PathBuf> = None;
    let mut out_path: Option<PathBuf> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--out" | "-o" => {
                i += 1;
                out_path = Some(PathBuf::from(
                    args.get(i).ok_or("missing path after --out")?,
                ));
            }
            other if !other.starts_with('-') => {
                source = Some(PathBuf::from(other));
            }
            other => return Err(format!("unknown option '{other}'")),
        }
        i += 1;
    }

    let src = source.ok_or("missing <pack.json | pack_dir>")?;
    let out = out_path.ok_or("--out <pack.vxpack> is required")?;
    let t0 = Instant::now();
    let limits = VoxletLimits::default();
    let pack = load_asset_pack(&src, &limits).map_err(|e| e.to_string())?;
    let report = validate_asset_pack(&pack, &limits);
    for w in &report.warnings {
        eprintln!("warning: {w}");
    }
    if !report.is_valid() {
        return Err(format!(
            "asset pack validation failed with {} error(s):\n  {}",
            report.errors.len(),
            report.errors.join("\n  ")
        ));
    }

    let encoded = pack.encode_vxpack().map_err(|e| e.to_string())?;
    if let Some(parent) = out.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
    }
    fs::write(&out, &encoded).map_err(|e| format!("failed to write '{}': {e}", out.display()))?;

    println!(
        "Built Asset Pack '{}' v{} -> {} ({:.1} KB LZ4 .vxpack in {:.1} ms)\n  bricks: {}, 2.5D cards: {}, rigs: {}",
        pack.meta.name,
        pack.meta.version,
        out.display(),
        encoded.len() as f64 / 1024.0,
        t0.elapsed().as_secs_f64() * 1000.0,
        pack.bricks.len(),
        pack.cards.len(),
        pack.rigs.len(),
    );
    Ok(())
}

