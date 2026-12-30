use std::fs;
use std::io::{BufReader, Read};
use std::path::PathBuf;
use std::time::Instant;

use serde_json::json;
use voxlet_compiler::validate_world_bundle;
use voxlet_format::{
    grid::{GridAddress, GridColor, GridEdit, GridFlight},
    VoxletLimits,
};

use super::read_or_compile_world;

#[derive(serde::Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum GridOperation {
    Paint(GridEdit),
    Motion {
        at: GridAddress,
        flight: GridFlight,
        expected: Option<GridColor>,
    },
}

pub fn run(args: &[String]) -> Result<(), String> {
    let mut source: Option<String> = None;
    let mut out_path: Option<PathBuf> = None;
    let mut as_json = false;
    let mut compact = false;
    let mut grid_edits = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--out" | "-o" => {
                i += 1;
                out_path = Some(PathBuf::from(
                    args.get(i).ok_or("missing path after --out")?,
                ));
            }
            "--grid-edits" => {
                i += 1;
                grid_edits = Some(args.get(i).ok_or("missing path after --grid-edits")?);
            }
            "--compact" => compact = true,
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

    let src = source.ok_or("missing <scene.json | input.vxc> input path")?;
    let out = out_path.ok_or("--out <bundle.vxc> is required")?;
    let t0 = Instant::now();
    let limits = VoxletLimits::default();
    let path = std::path::Path::new(&src);
    let bytes = fs::read(path).map_err(|e| format!("failed to read '{src}': {e}"))?;
    let (mut bundle, repacked) =
        if compact && grid_edits.is_none() && bytes.starts_with(&voxlet_format::VXC_MAGIC) {
            let (world, packed) = voxlet_format::v6::repack_compact(&bytes, &limits)
                .map_err(|e| format!("failed to repack .vxc: {e}"))?;
            (world, Some(packed))
        } else {
            (read_or_compile_world(path, &bytes)?, None)
        };
    drop(bytes);
    let mut flights = Vec::new();
    if let Some(file) = grid_edits {
        let input = fs::File::open(file).map_err(|e| format!("failed to read '{file}': {e}"))?;
        let meta = input.metadata().map_err(|e| e.to_string())?;
        let budget = limits.max_uncompressed_bytes as u64;
        if !meta.is_file() || meta.len() > budget {
            return Err(format!(
                "expected a regular grid edit file of at most {budget} bytes"
            ));
        }
        let edits: Vec<GridOperation> =
            serde_json::from_reader(BufReader::new(input.take(budget + 1)))
                .map_err(|e| format!("invalid grid edits: {e}"))?;
        for (index, edit) in edits.iter().enumerate() {
            match edit {
                GridOperation::Paint(edit) => edit.apply(&mut bundle, &limits).map(|_| ()),
                GridOperation::Motion {
                    at,
                    flight,
                    expected,
                } => flight
                    .apply(&mut bundle, at, *expected, &limits)
                    .map(|part| flights.push(json!({"at": at, "clip":flight.clip,"part":part}))),
            }
            .map_err(|e| format!("grid edit {index}: {e}"))?;
        }
    }
    let report = validate_world_bundle(&bundle, &limits);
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

    let encoded = if let Some(bytes) = repacked {
        Ok(bytes)
    } else if compact {
        voxlet_format::v6::encode_compact(&bundle)
    } else {
        bundle.encode_vxc()
    }
    .map_err(|e| e.to_string())?;
    if let Some(parent) = out.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
    }
    fs::write(&out, &encoded).map_err(|e| format!("failed to write '{}': {e}", out.display()))?;

    let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
    if as_json {
        let mut result = json!({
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
        });
        if !flights.is_empty() {
            result["grid_flights"] = json!(flights);
        }
        if compact {
            use voxlet_format::chunks::VxcChunkKind::*;
            let sections =
                voxlet_format::v6::storage_ranges(&encoded, &limits).map_err(|e| e.to_string())?;
            result["storage"] = json!(sections
                .into_iter()
                .map(|(kind, range)| {
                    let role = match kind {
                        SurfelLodTier => "geometry",
                        SurfelMorphTable => "morph",
                        _ => "motion",
                    };
                    (role, range.start, range.len())
                })
                .collect::<Vec<_>>());
        }
        println!(
            "{}",
            serde_json::to_string_pretty(&result).map_err(|e| e.to_string())?
        );
    } else {
        println!(
            "Built Scene '{}' -> {} ({:.1} KiB .vxc in {:.1} ms)\n  chunks: {}, dynamic bricks: {}, 2.5D cards: {} ({} placed), actors: {}, director cues: {}",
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
        for flight in flights {
            println!("  grid flight {} -> {}", flight["clip"], flight["part"]);
        }
    }
    Ok(())
}
