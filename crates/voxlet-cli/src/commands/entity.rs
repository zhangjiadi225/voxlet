//! Entity source compilation, inspection and isolated editing.
//!
//! Orchestrates L0–L4 representations declared in a single `entity.json` manifest:
//! compiles `.vxc` bundles with shared anchor palette & world scale, runs optional Sprite QA,
//! and renders L4 storyboards referencing representations as `@<rep_key>`.

pub(super) mod operations;
mod preview;
mod provider;
mod regions;
mod review;
mod scene;
mod split;

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use voxlet_compiler::entity::load_document;
use voxlet_compiler::{
    compile_entity_manifest, load_entity_manifest, scaffold_entity_manifest, EntityBuildReport,
};
use voxlet_format::{VoxletLimits, VoxletWorldBundle};

use super::render_qa::{evaluate_sprite_qa, render_sprite_filmstrip};

pub(super) const USAGE: &str = "entity init <entity_id> --out <entity.json> [--anchor <image.png>]
  voxlet entity build <entity.json> --out <out_dir> [--only <rep_key>] [--checks <checks.json>] [--max-vxc-bytes N] [--qa] [--render-video <out.mp4>]
  voxlet entity segment <image.png> --id <entity_id> --out <directory> --provider <executable> [--inpaint <executable>] [--options <json file>] [--license <license>] [--max-vxc-bytes N]
  voxlet entity segment <image.png> --id <entity_id> --out <directory> --parts <planes.json> --inpaint <executable> [--options <json file>] [--license <license>] [--max-vxc-bytes N]
    Use voxlet schema planes --example for reviewed masks or aligned layers with explicit inpainting targets.
  voxlet entity inspect <entity.json | entity-build.json> [--json]
  voxlet entity query <directory | source.json | sheet.png | scene.vxc | scene.json> [--request <JSON | file>] [--draft <operation_id>]
    Use preview_cpu for an unlit PNG or budget for scene bytes and posed point counts.
    Use world_history on a composed scene directory to read base_revision, or world_delta with base_scene_id.
    Use world_sites with filter.near, purpose and available_only. Submit site_edits in world_trial.
    Use world_changes with an optional history index for published actor, asset and site changes.
    Preflight local changes with world_preview, base_scene_id and edit. Run voxlet mcp for asynchronous voxlet_world_edit sessions.
    Use sprite_plan for grid, clip and anchor proposals. Review region_options before a regions query.
    Use path - and op shape_math with task.kind guide for geometry requests without a source.
    Use an editable entity to measure, pose or propose shape changes at a pinned revision.
    Use identity_catalog (without --draft) to list accepted targets or pass exact target {name,group} for appearance and partition metadata (tile-local cell_bounds, drawing_aliases, surface_aliases); read identity_bindings before partitioning and never guess pending or missing targets.
    Use identity_match (without --draft; check capabilities.identity_action_match) with revision and matching {identity_id,target:{name,group},destinations:[{name,action,beat}]} (no destination cells) to verify cross-action matches on accepted state; rejects malformed pins, pending/occupied names, duplicate destinations or effective beats (including loop seams), and yields ready:false or error on hidden drawings, ambiguity, no evidence or partial aliases (read-only; returns ready, match_id, matches, members and generation).
  voxlet entity edit <directory> --request <JSON | file>
    Use mode drawing with sheet, grid, source_id, output and task.kind guide, repair or share.
    Use shape_trial with tasks, operation_id and base_revision to stage local geometry corrections. Opt-in form target kind coverage (check capabilities.identity_form_coverage) uses the same fields as drawing with Linear sampling for mixed-contributor identity; conflicting mixed ownership becomes pending.
    Use identity_partition with operation_id, base_revision, base_generation, identity_id, exact target {name,group} and groups to split a verified identity_bindings group into 2+ groups covering its cells and particles exactly once, then refresh identity_catalog pins.
    Use identity_link (check capabilities.identity_action_match) with operation_id, base_revision, base_generation, matching (with identity_id pin) and match_id from a ready identity_match report to commit confirmed cross-action bindings atomically in one generation (metadata-only, no draft, never overwrites, recomputes the identical ready match); then refresh identity_catalog pins (generation and identity_id) before following up with identity_trial relay using the report's members.
    Use identity_trial with operation_id, base_revision, base_generation, identity_id, exact target {name,group}, and edit {kind:paint,rgb:[r,g,b]} or deform (e.g. {\"kind\":\"deform\",\"drawing\":{\"delta\":[1,0],\"shear_x\":1}}). Deform moves static __rest beat 0 in one or both domains (nearest canvas px, y down; patch-local named points, z up; nonzero shear_x adds extra offset at bottom and transforms normals and equal-area radii), requires moving at least one position per supplied side, protects aliases and occupied ink, and requires previewing identity_summary and checks before accept.
    Opt-in flow (check capabilities.identity_trial; same pins/explicit accept) {\"kind\":\"flow\",\"drawing\":{\"delta\":[1,0],\"radius\":4},\"surface\":{\"delta\":[1,0,0],\"radius\":4,\"spacing\":1.1}}: smooth falloff on connected unbound neighbors vs exact deform (fixed silhouette, protected other groups); surface spacing: one midpoint per stretched same-material supported edge; check identity_summary.flow.
    Opt-in adapt (check capabilities.identity_trial; same base_revision/base_generation/identity_id pins and explicit accept) {\"kind\":\"adapt\",\"surface\":{\"radius\":4,\"spacing\":1,\"passes\":6,\"repair_gaps\":false,\"delta\":[0,0,0]}}: bounded local surface split/merge passes (default passes 6, 1..=6, stops after an empty pass; optional delta and flow drawing; opt-in local repair_gaps default false); preview identity_summary.adapt (passes, moved_points, followers, split_points, merged_points, repaired_gaps, points_before, points_after, stable; if stable=false the cap was reached, do not automatically reapply motion) and checks before accept.
    Opt-in coordinate (check capabilities.identity_trial; same base_revision/base_generation/identity_id pins, explicit accept or discard) {\"kind\":\"coordinate\",\"members\":[{\"name\":\"rest\",\"group\":\"right\"}],\"drawing\":{\"delta\":[1,0],\"radius\":4},\"surface\":{\"delta\":[1,0,0],\"radius\":4,\"spacing\":1.1,\"max_strain\":0.5}}: primary target plus nonempty distinct confirmed members (never merges identities) with at least one control; same static __rest beat 0, same part/reps, disjoint addresses, no requested-domain aliases, one surface patch; preserves unselected pins and rejects atomically if any moved surface link loses support or exceeds max_strain (default 0.5, 0..=1); preview identity_summary.coordinate (members, checked_links, max_observed_strain), also_affected and checks before accept or discard.
    Opt-in relay (check capabilities.identity_trial; same pins, explicit accept or discard) {\"kind\":\"relay\",\"members\":[{\"name\":\"wave\",\"group\":\"spot\"}],\"rgb\":[30,60,90]}: primary target plus nonempty distinct confirmed members on same part/reps with distinct effective drawing beats and the exact same nonempty particle set (no nonparticipant aliases, duplicate beats or no-op); applies rgb once per drawing and once to shared surface preserving alpha/locks; preview identity_summary.relay (members, drawings_changed), also_affected and checks before accept or discard.
    Use mode split on a new directory with image, mask, layers or named segments.
    Use opt-in mode identity_import on a new directory with non-tiled input and regions [{part,group,rect?}] (optional sampled [x,y,w,h] after max_edge) for unconfirmed static REST suggestions only. Call save_identity only after comparing same-source evidence, identity_import.tables and unconfirmed. Never infer from independent mesh or occlusion.
    For an existing scene, use world_trial / world_accept / world_discard / world_restore / world_compact at the library root.
    Use world_identity_trial at the library root with scene, base_revision from world_history, operation_id and identity_edit {actor,scope:\"actor\"|\"asset\",base_generation,identity_id,target,edit} (using source identity_catalog generation/identity_id; actor scope clones a shared alias for that actor only, asset scope edits all actors sharing that alias); finish or roll back with ordinary world_accept, world_discard or world_restore, including private reviews (review_required).
    Query probe_region for a posed selection. Trial draw, split or set_joint on editable particles.
    Use insert_key, update_key or remove_key in milliseconds for independent joint tracks.
    Read history and describe before editing drivers. See voxlet schema entity-edit --schema.
    For scene or scene_render with request.preview use the library root and omit --draft.";

pub fn run(args: &[String]) -> Result<(), String> {
    let Some(sub) = args.first().map(String::as_str) else {
        return Err(format!("usage:\n  voxlet {USAGE}"));
    };
    match sub {
        "-h" | "--help" => {
            println!("voxlet {USAGE}");
            Ok(())
        }
        "segment" => provider::run(&args[1..]),
        "init" => run_init(&args[1..]),
        "build" => run_build(&args[1..]),
        "query" | "edit" => operations::run(sub == "edit", &args[1..]),
        "inspect" => run_inspect(&args[1..]),
        other => Err(format!(
            "unknown entity subcommand '{other}'\nusage:\n  voxlet {USAGE}"
        )),
    }
}

fn run_init(args: &[String]) -> Result<(), String> {
    let mut entity_id: Option<String> = None;
    let mut out_path: Option<PathBuf> = None;
    let mut anchor: Option<String> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--out" | "-o" => {
                i += 1;
                out_path = Some(PathBuf::from(
                    args.get(i).ok_or("missing --out <entity.json>")?,
                ));
            }
            "--anchor" => {
                i += 1;
                anchor = Some(args.get(i).ok_or("missing --anchor <image>")?.to_string());
            }
            other if !other.starts_with('-') => {
                entity_id = Some(other.to_string());
            }
            other => return Err(format!("unknown option '{other}'")),
        }
        i += 1;
    }

    let id = entity_id.ok_or("missing <entity_id>")?;
    let out = out_path.ok_or("--out <entity.json> is required")?;
    let manifest = scaffold_entity_manifest(&id, anchor.as_deref());
    if let Some(parent) = out.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
    }
    let text = serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())?;
    fs::write(&out, text).map_err(|e| e.to_string())?;
    println!("Initialized entity manifest '{}' -> {}", id, out.display());
    Ok(())
}

fn run_build(args: &[String]) -> Result<(), String> {
    let mut manifest_path: Option<PathBuf> = None;
    let mut out_dir: Option<PathBuf> = None;
    let mut only_rep: Option<String> = None;
    let mut max_bytes: Option<usize> = None;
    let mut run_qa = false;
    let mut checks = None;
    let mut video_out: Option<String> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--out" | "-o" => {
                i += 1;
                out_dir = Some(PathBuf::from(args.get(i).ok_or("missing --out <dir>")?));
            }
            "--only" => {
                i += 1;
                only_rep = Some(args.get(i).ok_or("missing --only <rep_key>")?.to_string());
            }
            "--max-vxc-bytes" => {
                i += 1;
                max_bytes = Some(
                    args.get(i)
                        .ok_or("missing --max-vxc-bytes")?
                        .parse()
                        .map_err(|_| "invalid --max-vxc-bytes")?,
                );
            }
            "--checks" => {
                i += 1;
                checks = Some(Path::new(args.get(i).ok_or("missing --checks <file>")?));
            }
            "--qa" => {
                run_qa = true;
            }
            "--render-video" => {
                i += 1;
                video_out = Some(
                    args.get(i)
                        .ok_or("missing --render-video <out.mp4>")?
                        .to_string(),
                );
            }
            other if !other.starts_with('-') => {
                manifest_path = Some(PathBuf::from(other));
            }
            other => return Err(format!("unknown option '{other}'")),
        }
        i += 1;
    }

    let mpath = manifest_path.ok_or("missing <entity.json> path")?;
    let out = out_dir.ok_or("--out <out_dir> is required")?;
    let t0 = Instant::now();

    let report = if let Some(path) = checks {
        if only_rep.is_some() {
            return Err("a versioned entity needs all representations".into());
        }
        let source = load_document(&mpath)
            .map_err(|e| e.to_string())?
            .ok_or("--checks expects an entity with editable parts")?;
        let policy = voxlet_compiler::media::storage::read_json(path).map_err(|e| e.to_string())?;
        voxlet_authoring::repository::Index::create(&out, &source, policy)?.build
    } else {
        compile_entity_manifest(&mpath, &out, only_rep.as_deref()).map_err(|e| e.to_string())?
    };

    println!(
        "Built entity '{}' ({} representations) -> {} in {:.1} ms",
        report.entity_id,
        report.representations.len(),
        out.display(),
        t0.elapsed().as_secs_f64() * 1000.0
    );
    if let Some(anchor) = &report.anchor_asset_path {
        println!("  anchor: {anchor}");
    }
    for rep in report.representations.values() {
        if let Some(budget) = max_bytes.filter(|b| rep.vxc_bytes > *b) {
            eprintln!(
                "warning: {} uses {} bytes, exceeding --max-vxc-bytes {budget}",
                rep.key, rep.vxc_bytes
            );
        }
        println!(
            "  - {} [{}]: {:.1} KB ({} frames, {}, clips: [{}]) -> {}",
            rep.key,
            rep.kind,
            rep.vxc_bytes as f64 / 1024.0,
            rep.frames,
            rep.resolution,
            rep.clip_ids.join(", "),
            rep.vxc_path
        );
    }

    if run_qa {
        let qa_root = out.join("qa");
        fs::create_dir_all(&qa_root).map_err(|e| e.to_string())?;
        let limits = VoxletLimits::default();
        for rep in report.representations.values() {
            let path = if rep.asset.is_some() {
                out.join(&rep.vxc_path)
            } else {
                PathBuf::from(&rep.vxc_path)
            };
            let bytes = fs::read(path).map_err(|e| e.to_string())?;
            let bundle =
                VoxletWorldBundle::decode_vxc(&bytes, &limits).map_err(|e| e.to_string())?;
            let has_tc_card = bundle.cards.iter().any(|c| c.is_true_color());
            if !has_tc_card {
                continue;
            }
            let qa = evaluate_sprite_qa(&bundle);
            let qa_dir = qa_root.join(&rep.key);
            fs::create_dir_all(&qa_dir).map_err(|e| e.to_string())?;
            let json_path = qa_dir.join("sprite-qa.json");
            let text = serde_json::to_string_pretty(&qa).map_err(|e| e.to_string())?;
            fs::write(&json_path, text).map_err(|e| e.to_string())?;
            if let Some(strip) = render_sprite_filmstrip(&bundle, &qa) {
                strip
                    .save(qa_dir.join("sprite-filmstrip.png"))
                    .map_err(|e| e.to_string())?;
            }
            let issue_count: usize = qa.cards.iter().map(|c| c.issues.len()).sum();
            println!(
                "  QA [{}]: passed={}, issues={} -> {}",
                rep.key,
                qa.passed,
                issue_count,
                json_path.display()
            );
        }
    }

    if let Some(out_mp4) = video_out {
        let sb_path = report
            .resolved_storyboard_path
            .as_ref()
            .ok_or("cannot --render-video: entity.json has no 'storyboard' field")?;
        let primary_vxc = report
            .primary_vxc_path
            .as_ref()
            .ok_or("cannot --render-video: no primary representation compiled")?;
        let rv_args = vec![
            primary_vxc.clone(),
            "--storyboard".into(),
            sb_path.clone(),
            "--out".into(),
            out_mp4,
            "--width".into(),
            "960".into(),
            "--height".into(),
            "540".into(),
            "--upscale".into(),
            "2".into(),
        ];
        super::render_video::run(&rv_args)?;
    }

    Ok(())
}

fn run_inspect(args: &[String]) -> Result<(), String> {
    let mut path: Option<PathBuf> = None;
    let mut as_json = false;
    for arg in args {
        match arg.as_str() {
            "--json" => as_json = true,
            other if !other.starts_with('-') => path = Some(PathBuf::from(other)),
            other => return Err(format!("unknown option '{other}'")),
        }
    }
    let p = path.ok_or("missing <entity.json | entity-build.json> path")?;
    let raw = fs::read_to_string(&p).map_err(|e| e.to_string())?;

    if let Ok(build_rep) = serde_json::from_str::<EntityBuildReport>(&raw) {
        if build_rep
            .representations
            .values()
            .any(|rep| rep.asset.is_some())
        {
            for rep in build_rep.representations.values() {
                rep.verify(p.parent().unwrap_or(Path::new(".")))
                    .map_err(|e| e.to_string())?;
            }
        }
        if as_json {
            println!(
                "{}",
                serde_json::to_string_pretty(&build_rep).map_err(|e| e.to_string())?
            );
        } else {
            println!(
                "EntityBuild '{}' ({}, license: {})",
                build_rep.entity_id, build_rep.display_name, build_rep.license
            );
            for rep in build_rep.representations.values() {
                println!(
                    "  - {} [{}]: {:.1} KB, {}, clips=[{}]",
                    rep.key,
                    rep.kind,
                    rep.vxc_bytes as f64 / 1024.0,
                    rep.resolution,
                    rep.clip_ids.join(", ")
                );
            }
        }
        return Ok(());
    }

    if let Some(doc) = load_document(&p).map_err(|e| e.to_string())? {
        doc.validate()?;
        if as_json {
            println!(
                "{}",
                serde_json::to_string_pretty(&doc).map_err(|e| e.to_string())?
            );
        } else {
            println!("Entity '{}' ({})", doc.entity_id, doc.revision()?);
            for id in doc.part_order()? {
                println!("  - {id} [{}]", doc.parts[id].role);
            }
        }
        return Ok(());
    }
    let manifest = load_entity_manifest(Path::new(&p)).map_err(|e| e.to_string())?;
    if as_json {
        println!(
            "{}",
            serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())?
        );
    } else {
        println!(
            "Entity '{}' ({}, license: {}, world_height: {}v, palette: {:?})",
            manifest.entity_id,
            manifest.display_name,
            manifest.license,
            manifest.world_height_voxels,
            manifest.palette_colors
        );
        if let Some(a) = &manifest.anchor {
            println!("  anchor: {a}");
        }
        for (k, spec) in &manifest.representations {
            println!("  - {k} [{}]", spec.kind_name());
        }
        if let Some(sb) = &manifest.storyboard {
            println!("  storyboard: {sb}");
        }
    }
    Ok(())
}
