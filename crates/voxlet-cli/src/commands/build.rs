use std::fs;
use std::path::PathBuf;
use std::time::Instant;

use serde_json::json;
use voxlet_compiler::validate_world_bundle;
use voxlet_format::VoxletLimits;

use super::load_or_compile_world;

pub fn run(args: &[String]) -> Result<(), String> {
    let mut source: Option<String> = None;
    let mut out_path: Option<PathBuf> = None;
    let mut as_json = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--out" | "-o" => {
                i += 1;
                out_path = Some(PathBuf::from(
                    args.get(i).ok_or("missing path after --out")?,
                ));
            }
            "--json" => {
                as_json = true;
            }
            other if !other.starts_with('-') => {
                source = Some(other.to_string());
            }
            other => return Err(format!("unknown option '{other}'")),
        }
        i += 1;
    }

    let src = source.ok_or("missing <scene.json> input path")?;
    let out = out_path.ok_or("--out <bundle.vxc> is required")?;
    let t0 = Instant::now();
    let bundle = load_or_compile_world(&src)?;
    let report = validate_world_bundle(&bundle, &VoxletLimits::default());
    for w in &report.warnings {
        eprintln!("warning: {w}");
    }
    if !report.is_valid() {
        return Err(format!(
            "validation failed with {} error(s):\n  {}",
            report.errors.len(),
            report.errors.join("\n  ")
        ));
    }

    let encoded = bundle.encode_vxc().map_err(|e| e.to_string())?;
    if let Some(parent) = out.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
    }
    fs::write(&out, &encoded).map_err(|e| format!("failed to write '{}': {e}", out.display()))?;

    let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
    if as_json {
        println!(
            "{}",
            serde_json::to_string_pretty(&json!({
                "ok": true,
                "id": bundle.meta.id,
                "title": bundle.meta.title,
                "out_vxc": out.display().to_string(),
                "vxc_bytes": encoded.len(),
                "warnings": report.warnings,
                "counts": {
                    "chunks": bundle.chunks.len(),
                    "bricks": bundle.bricks.len(),
                    "cards": bundle.cards.len(),
                    "placed_cards": bundle.placed_cards.len(),
                    "surfels": bundle.surfels.len(),
                    "actors": bundle.actors.len(),
                    "director_cues": bundle.director_cues.len(),
                },
                "elapsed_ms": elapsed_ms,
            }))
            .map_err(|e| e.to_string())?
        );
    } else {
        println!(
            "Built Scene '{}' -> {} ({:.1} KB LZ4 .vxc in {:.1} ms)\n  chunks: {}, dynamic bricks: {}, 2.5D cards: {} ({} placed), actors: {}, director cues: {}",
            bundle.meta.title,
            out.display(),
            encoded.len() as f64 / 1024.0,
            elapsed_ms,
            bundle.chunks.len(),
            bundle.bricks.len(),
            bundle.cards.len(),
            bundle.placed_cards.len(),
            bundle.actors.len(),
            bundle.director_cues.len(),
        );
    }
    Ok(())
}

