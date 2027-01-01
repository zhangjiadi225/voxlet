mod selection;
pub(super) use selection::inspect_or_copy;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

use serde_json::{json, Value};
use voxlet_compiler::entity::{Document, Representation};
use voxlet_compiler::pipelines::mesh::{
    bake_mesh_file_with_anim_options, detect_topology_change, AuthoringMesh, BakeAnimMode,
    BakeAnimOptions, EditableImportClassification, MeshRepresentation,
};
use voxlet_compiler::pipelines::surface::Shape;

use super::TempWorkDir;

// Reassigning materials can move a sample to another patch without changing
// faces or bones. Compare the addresses used by actual edits, in source order.
fn point_addresses(doc: &Document) -> impl Iterator<Item = (&str, &str, &str)> {
    let surface = match doc.representations.get("solid") {
        Some(Representation::Surface(model)) => Some(model),
        _ => None,
    };
    surface.into_iter().flat_map(|model| {
        model.nodes.iter().flat_map(|(part, node)| {
            node.patches.iter().flat_map(move |(patch, data)| {
                let points = match &data.shape {
                    Shape::Points { points } => Some(points),
                    _ => None,
                };
                points.into_iter().flat_map(move |points| {
                    points
                        .keys()
                        .map(move |point| (part.as_str(), patch.as_str(), point.as_str()))
                })
            })
        })
    })
}

/// Inspect the original mesh, before playback-only rig or material changes.
/// Without a destination this only classifies the input and never writes a project.
pub(super) fn editable_report(
    id: &str,
    loaded: &AuthoringMesh,
    resolution: u16,
    max_surfels: Option<usize>,
    destination: Option<&Path>,
) -> Result<Value, String> {
    use voxlet_authoring::repository::Index;

    match loaded.classify(id, 0.5, resolution, max_surfels) {
        EditableImportClassification::PlaybackOnly { reasons } => {
            Ok(json!({"editable":false,"reasons":reasons}))
        }
        EditableImportClassification::Editable {
            document,
            provenance,
        } => {
            let mut report = json!({
                "editable":true, "revision":document.revision()?,
                "source_content_id":provenance.source_content_id, "samples":provenance.samples.len()
            });
            if let Some(dir) = destination {
                if dir.join("entity-build.json").exists() {
                    let active = Index::open(dir)?.current(dir)?;
                    let old = active.source(dir)?;
                    let prior = old
                        .model_provenance
                        .as_ref()
                        .ok_or("output already contains an unrelated project")?;
                    let diff = detect_topology_change(prior, &provenance);
                    return Ok(json!({
                        "editable":false,"existing_project_preserved":true,"topology":diff,
                        "existing_revision":active.report.revision,
                        "same_source":prior.source_content_id == provenance.source_content_id,
                        "same_point_addresses":point_addresses(&old).eq(point_addresses(&document)),
                        "reason":"Output already contains an editable project. Use a new directory for this import."
                    }));
                }
                let index = Index::create(dir, &document, Default::default())?;
                report["out"] = json!(dir);
                report["primary_vxc_path"] = json!(index.build.primary_vxc_path);
            }
            Ok(report)
        }
    }
}

fn parse_representation(s: &str) -> Result<MeshRepresentation, String> {
    match s.to_ascii_lowercase().as_str() {
        "sparse-voxel" | "sparse_voxel" | "voxel" | "dda" => Ok(MeshRepresentation::SparseVoxel),
        "surfel" | "surfels" | "particle" | "particles" => Ok(MeshRepresentation::Surfel),
        other => Err(format!(
            "invalid --representation '{other}', expected sparse-voxel or surfel"
        )),
    }
}

fn parse_anim_mode(s: &str) -> Result<BakeAnimMode, String> {
    match s.to_ascii_lowercase().as_str() {
        "auto" => Ok(BakeAnimMode::Auto),
        "static" => Ok(BakeAnimMode::Static),
        "parts" => Ok(BakeAnimMode::Parts),
        "frames" => Ok(BakeAnimMode::Frames),
        other => Err(format!(
            "invalid --anim-mode '{other}', expected auto, static, parts, or frames"
        )),
    }
}

fn run_auto_rig_adapter(cmd_str: &str, in_mesh: &PathBuf, id: &str) -> Result<PathBuf, String> {
    let mut parts = cmd_str.split_whitespace();
    let program = parts.next().ok_or("empty --auto-rig-cmd")?;
    let extra_args: Vec<&str> = parts.collect();
    let temp_path =
        std::env::temp_dir().join(format!("voxlet_autorig_{}_{}.glb", std::process::id(), id));
    let status = Command::new(program)
        .args(&extra_args)
        .arg(in_mesh)
        .arg(&temp_path)
        .status()
        .map_err(|e| format!("failed to launch --auto-rig-cmd '{program}': {e}"))?;
    if !status.success() {
        let _ = fs::remove_file(&temp_path);
        return Err(format!("--auto-rig-cmd exited with status {status}"));
    }
    if !temp_path.exists() {
        return Err(format!(
            "--auto-rig-cmd did not produce expected output '{}'",
            temp_path.display()
        ));
    }
    Ok(temp_path)
}

pub fn run(args: &[String]) -> Result<(), String> {
    let mut mesh_path: Option<PathBuf> = None;
    let mut out_pack: Option<PathBuf> = None;
    let mut out_scene: Option<PathBuf> = None;
    let mut id = "baked_mesh".to_string();
    let mut resolution: u16 = 128;
    let mut anim_opts = BakeAnimOptions::default();
    let mut auto_rig_cmd: Option<String> = None;
    let mut editable_out: Option<PathBuf> = None;
    let mut inspect = false;
    let mut static_parts = None;
    let mut playback_option = false;
    let mut as_json = false;

    let mut i = 0;
    while i < args.len() {
        playback_option |= matches!(
            args[i].as_str(),
            "--representation"
                | "--rep"
                | "--anim-mode"
                | "--bake-fps"
                | "--surfel-outline"
                | "--retarget-presets"
                | "--retarget-clip"
                | "--attach-modular-sockets"
                | "--auto-rig-cmd"
        );
        match args[i].as_str() {
            "--out-pack" => {
                i += 1;
                out_pack = Some(PathBuf::from(
                    args.get(i).ok_or("missing --out-pack <pack.vxpack>")?,
                ));
            }
            "--out-scene" | "--out-vxc" => {
                i += 1;
                out_scene = Some(PathBuf::from(
                    args.get(i).ok_or("missing --out-vxc <scene.vxc>")?,
                ));
            }
            "-o" => {
                i += 1;
                let p = PathBuf::from(args.get(i).ok_or("missing -o <path>")?);
                if p.extension().and_then(|e| e.to_str()) == Some("vxpack") {
                    out_pack = Some(p);
                } else {
                    out_scene = Some(p);
                }
            }
            "--json" => {
                as_json = true;
            }
            "--id" => {
                i += 1;
                id = args.get(i).ok_or("missing --id")?.to_string();
            }
            "--resolution" | "--res" => {
                i += 1;
                resolution = args
                    .get(i)
                    .ok_or("missing --resolution")?
                    .parse()
                    .map_err(|_| "invalid --resolution")?;
            }
            "--representation" | "--rep" => {
                i += 1;
                let s = args
                    .get(i)
                    .ok_or("missing --representation <sparse-voxel|surfel>")?;
                anim_opts.representation = parse_representation(s)?;
            }
            "--surfel-outline" => {
                anim_opts.surfel_outline = true;
            }
            "--max-surfels" => {
                i += 1;
                anim_opts.max_surfels = Some(
                    args.get(i)
                        .ok_or("missing --max-surfels <N>")?
                        .parse()
                        .map_err(|_| "invalid --max-surfels")?,
                );
            }
            "--anim-mode" => {
                i += 1;
                let s = args
                    .get(i)
                    .ok_or("missing --anim-mode <auto|static|parts|frames>")?;
                anim_opts.mode = parse_anim_mode(s)?;
            }
            "--bake-fps" => {
                i += 1;
                anim_opts.bake_fps = args
                    .get(i)
                    .ok_or("missing --bake-fps <N>")?
                    .parse()
                    .map_err(|_| "invalid --bake-fps")?;
            }
            "--retarget-presets" => {
                anim_opts.retarget_presets = true;
            }
            "--retarget-clip" => {
                i += 1;
                anim_opts.retarget_clip_paths.push(PathBuf::from(
                    args.get(i).ok_or("missing --retarget-clip <anim.glb>")?,
                ));
            }
            "--attach-modular-sockets" => {
                anim_opts.attach_modular_sockets = true;
            }
            "--auto-rig-cmd" => {
                i += 1;
                auto_rig_cmd = Some(
                    args.get(i)
                        .ok_or("missing --auto-rig-cmd <cmd>")?
                        .to_string(),
                );
            }
            "--inspect-editable" => inspect = true,
            "--static-parts" => {
                i += 1;
                let recipe = args
                    .get(i)
                    .ok_or("missing --static-parts <selection.json>")?;
                let bytes = fs::read(recipe).map_err(|e| format!("{recipe}: {e}"))?;
                static_parts = Some(
                    serde_json::from_slice(&bytes)
                        .map_err(|e| format!("invalid static parts: {e}"))?,
                );
            }
            "--editable-out" => {
                i += 1;
                editable_out = Some(PathBuf::from(
                    args.get(i).ok_or("missing --editable-out <dir>")?,
                ));
            }
            other if !other.starts_with('-') => {
                mesh_path = Some(PathBuf::from(other));
            }
            other => return Err(format!("unknown option '{other}'")),
        }
        i += 1;
    }

    let mp = mesh_path.ok_or("missing <model.glb|model.vrm|model.obj>")?;
    if inspect || static_parts.is_some() {
        if out_pack.is_some() || out_scene.is_some() || playback_option {
            return Err("use a separate bake for playback outputs and animation options".into());
        }
        if inspect && editable_out.is_some() {
            return Err("--inspect-editable is read-only, omit --editable-out".into());
        }
        if !inspect && editable_out.is_none() {
            return Err("--static-parts needs --inspect-editable or --editable-out".into());
        }
        let loaded = AuthoringMesh::from_file(&mp).map_err(|e| e.to_string())?;
        let mut report = inspect_or_copy(
            &id,
            loaded,
            resolution,
            anim_opts.max_surfels,
            static_parts,
            editable_out.as_deref(),
        )?;
        report["input_path"] = json!(mp);
        println!(
            "{}",
            serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?
        );
        return Ok(());
    }
    if out_pack.is_none() && out_scene.is_none() {
        return Err(
            "at least one of --out-vxc <scene.vxc> or --out-pack <pack.vxpack> is required".into(),
        );
    }
    let _temp_pack = if out_pack.is_none() {
        Some(TempWorkDir::new("bake-mesh")?)
    } else {
        None
    };
    let op = out_pack
        .clone()
        .unwrap_or_else(|| _temp_pack.as_ref().unwrap().0.join(format!("{id}.vxpack")));
    let t0 = Instant::now();

    let mut temp_rigged: Option<PathBuf> = None;
    let effective_input = if let Some(cmd) = auto_rig_cmd.as_deref() {
        let rigged = run_auto_rig_adapter(cmd, &mp, &id)?;
        temp_rigged = Some(rigged.clone());
        rigged
    } else {
        mp
    };

    let res = bake_mesh_file_with_anim_options(
        &effective_input,
        &op,
        out_scene.as_deref(),
        &id,
        resolution,
        &anim_opts,
    )
    .map_err(|e| e.to_string());

    let editable = if res.is_ok() && editable_out.is_some() {
        Some(AuthoringMesh::from_file(&effective_input))
    } else {
        None
    };
    if let Some(tp) = temp_rigged {
        let _ = fs::remove_file(tp);
    }
    let rep = res?;
    let editable_status = match (editable_out, editable) {
        (Some(dir), Some(loaded)) => Some(editable_report(
            &id,
            &loaded.map_err(|e| e.to_string())?,
            resolution,
            anim_opts.max_surfels,
            Some(&dir),
        )?),
        _ => None,
    };
    if !as_json {
        if let Some(status) = &editable_status {
            println!("Editable import: {status}");
        }
        if let Some(report) = &rep.anim_report {
            println!(
                "Animation sampling: {}",
                serde_json::to_string(report).map_err(|e| e.to_string())?
            );
        }
    }
    let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
    if as_json {
        let vxc_bytes = out_scene
            .as_deref()
            .and_then(|p| fs::metadata(p).ok().map(|m| m.len()));
        println!(
            "{}",
            serde_json::to_string_pretty(&json!({
                "ok": true,
                "id": id,
                "representation": if rep.surfel_count > 0 { "surfel" } else { "sparse_voxel" },
                "out_pack": out_pack.as_ref().map(|p| p.display().to_string()),
                "out_vxc": out_scene.as_ref().map(|p| p.display().to_string()),
                "vxc_bytes": vxc_bytes,
                "dims": rep.brick_dims,
                "active_voxels": rep.active_voxels,
                "surfel_count": rep.surfel_count,
                "surfel_skinned_joints": rep.surfel_skinned_joints,
                "surfel_vram_bytes": rep.surfel_vram_bytes,
                "surfel_lod_tiers": rep.surfel_lod_tiers,
                "editable": editable_status,
                "animation": rep.anim_report,
                "elapsed_ms": elapsed_ms,
            }))
            .map_err(|e| e.to_string())?
        );
    } else if rep.surfel_count > 0 {
        let primary_out = out_scene.as_deref().unwrap_or(op.as_path());
        println!(
            "Baked hollow surfel shell '{}' -> {} in {:.1} ms\n  surfels: {}, skinned joints: {}, VRAM: {:.1} KB, LOD tiers: {}, coverage: {:.1}%, outline: {}",
            id,
            primary_out.display(),
            elapsed_ms,
            rep.surfel_count,
            rep.surfel_skinned_joints,
            rep.surfel_vram_bytes as f64 / 1024.0,
            rep.surfel_lod_tiers,
            rep.surfel_coverage_ratio * 100.0,
            anim_opts.surfel_outline
        );
    } else {
        let primary_out = out_scene.as_deref().unwrap_or(op.as_path());
        println!(
            "Baked sparse surface '{}' -> {} in {:.1} ms\n  dims: {:?}, macro grid: {:?}, occupied 8^3 blocks: {}/{} ({:.1}%), active surface voxels: {}",
            id,
            primary_out.display(),
            elapsed_ms,
            rep.brick_dims,
            rep.macro_grid_dims,
            rep.occupied_blocks,
            rep.total_blocks,
            rep.occupancy_ratio * 100.0,
            rep.active_voxels
        );
    }
    Ok(())
}
