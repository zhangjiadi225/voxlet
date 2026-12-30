//! Independent `EffectCommand` JSON authoring, combination, transformation, and GPU-free binding checks.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::{json, Value};
use voxlet_format::{VoxletLimits, VoxletWorldBundle};
use voxlet_gpu::effects::{EffectAnchor, EffectCommand, EffectKind};

use super::{load_or_compile_world, write_once};

#[derive(Debug, Clone)]
pub(crate) struct EffectCheckReport {
    pub ok: bool,
    pub scene_checked: bool,
    pub scene_id: Option<String>,
    pub stats: Value,
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
    pub scene_bindings: Option<Value>,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct TransformOptions {
    pub drop_ids: Vec<String>,
    pub replace_clips: bool,
    pub shift_ms: Option<i64>,
}

/// Build a single copy-pasteable `glow` command bound to the first valid actor or world space.
pub(crate) fn example_commands(bundle: Option<&VoxletWorldBundle>) -> Vec<EffectCommand> {
    let ground_z = bundle.map_or(0.0, |b| b.environment.base_ground_z);
    let anchor = bundle
        .and_then(|b| {
            b.actors
                .iter()
                .find(|a| b.rigs.iter().any(|r| r.id == a.rig_id))
        })
        .map(|actor| json!({ "actor": actor.id }))
        .unwrap_or_else(|| json!({ "world": [0.0, 0.0, ground_z + 8.0] }));

    let cmd = serde_json::from_value::<EffectCommand>(json!({
        "op": "play",
        "id": "example_glow",
        "startMs": 0,
        "tracks": [{
            "durationMs": 1500,
            "at": anchor,
            "color": 0xffd700u32,
            "alpha": 0.9,
            "fadeInMs": 150,
            "fadeOutMs": 300,
            "effect": {
                "kind": "glow",
                "radius": 18.0
            }
        }]
    }))
    .expect("built-in example glow command must deserialize");
    vec![cmd]
}

pub(crate) fn load_effects_file(path: &Path) -> Result<Vec<EffectCommand>, String> {
    let meta = fs::metadata(path)
        .map_err(|e| format!("failed to inspect effects file '{}': {e}", path.display()))?;
    if !meta.is_file() {
        return Err(format!(
            "effects path '{}' must be a regular JSON file",
            path.display()
        ));
    }
    let limit = VoxletLimits::default().max_uncompressed_bytes as u64;
    if meta.len() > limit {
        return Err(format!(
            "effects file '{}' exceeds budget ({} > {} bytes)",
            path.display(),
            meta.len(),
            limit
        ));
    }
    let text = fs::read_to_string(path)
        .map_err(|e| format!("failed reading effects file '{}': {e}", path.display()))?;
    parse_effects_str(&text, &path.display().to_string())
}

pub(crate) fn parse_effects_str(raw: &str, label: &str) -> Result<Vec<EffectCommand>, String> {
    let limit = VoxletLimits::default().max_uncompressed_bytes;
    if raw.len() > limit {
        return Err(format!(
            "effects input '{label}' exceeds budget ({} > {limit} bytes)",
            raw.len()
        ));
    }
    serde_json::from_str::<Vec<EffectCommand>>(raw)
        .map_err(|e| format!("invalid EffectCommand array in '{label}': {e}"))
}

pub(crate) fn parse_effects_value(value: &Value) -> Result<Vec<EffectCommand>, String> {
    if !value.is_array() {
        return Err("effects must be a JSON array of EffectCommand objects".into());
    }
    serde_json::from_value::<Vec<EffectCommand>>(value.clone())
        .map_err(|e| format!("invalid EffectCommand array: {e}"))
}

pub(crate) fn save_effects_file(path: &Path, commands: &[EffectCommand]) -> Result<usize, String> {
    let is_json = path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("json"));
    if !is_json {
        return Err(format!(
            "expected a .json file path for effects output, got '{}'",
            path.display()
        ));
    }
    let bytes = serde_json::to_vec_pretty(commands)
        .map_err(|e| format!("failed serializing effects JSON: {e}"))?;
    write_once(path, &bytes)?;
    Ok(bytes.len())
}

fn shift_time_ms(value: u64, delta: i64, context: &str) -> Result<u64, String> {
    let shifted = i128::from(value) + i128::from(delta);
    u64::try_from(shifted)
        .map_err(|_| format!("{context}: shifting {value} ms by {delta} ms overflows u64"))
}

pub(crate) fn transform_commands(
    mut commands: Vec<EffectCommand>,
    opts: &TransformOptions,
) -> Result<Vec<EffectCommand>, String> {
    if !opts.drop_ids.is_empty() {
        commands.retain(|cmd| match cmd {
            EffectCommand::Play { id, .. } | EffectCommand::Cancel { id } => {
                !opts.drop_ids.iter().any(|drop| drop == id)
            }
            _ => true,
        });
    }

    if opts.replace_clips {
        let mut out: Vec<EffectCommand> = Vec::with_capacity(commands.len());
        let mut active: HashMap<String, usize> = HashMap::new();
        for cmd in commands {
            match cmd {
                EffectCommand::Clear {} => {
                    active.clear();
                    out.push(cmd);
                }
                EffectCommand::Cancel { id } => {
                    active.remove(&id);
                    out.push(EffectCommand::Cancel { id });
                }
                EffectCommand::Play { ref id, .. } => {
                    if let Some(&slot) = active.get(id) {
                        out[slot] = cmd;
                    } else {
                        active.insert(id.clone(), out.len());
                        out.push(cmd);
                    }
                }
                _ => out.push(cmd),
            }
        }
        commands = out;
    }

    if let Some(delta) = opts.shift_ms {
        if delta != 0 {
            for (idx, cmd) in commands.iter_mut().enumerate() {
                match cmd {
                    EffectCommand::Play { start_ms, id, .. } => {
                        *start_ms = shift_time_ms(
                            *start_ms,
                            delta,
                            &format!("effects[{idx}] play '{id}'"),
                        )?;
                    }
                    EffectCommand::Clock { time_ms: Some(t) } => {
                        *t = shift_time_ms(*t, delta, &format!("effects[{idx}] clock"))?;
                    }
                    _ => {}
                }
            }
        }
    }

    Ok(commands)
}

fn json_tag<T: Serialize>(value: &T, key: &str) -> String {
    serde_json::to_value(value)
        .ok()
        .and_then(|v| v.get(key).and_then(Value::as_str).map(str::to_string))
        .unwrap_or_else(|| "unknown".into())
}

fn record_anchor(
    anchor: &EffectAnchor,
    actors: &mut BTreeSet<String>,
    bones: &mut BTreeSet<String>,
    sockets: &mut BTreeSet<String>,
    world_anchors: &mut usize,
) {
    match anchor {
        EffectAnchor::World { .. } => {
            *world_anchors += 1;
        }
        EffectAnchor::Actor {
            actor,
            bone,
            socket,
            ..
        } => {
            actors.insert(actor.clone());
            if let Some(bone) = bone {
                bones.insert(format!("{actor}.{bone}"));
            }
            if let Some(socket) = socket {
                sockets.insert(format!("{actor}.{socket}"));
            }
        }
    }
}

fn scene_bindings(bundle: &VoxletWorldBundle) -> Value {
    let actors: Vec<Value> = bundle
        .actors
        .iter()
        .map(|actor| {
            let rig = bundle.rigs.iter().find(|r| r.id == actor.rig_id);
            let bones: Vec<&str> = rig
                .map(|r| r.bones.iter().map(|b| b.id.as_str()).collect())
                .unwrap_or_default();
            let sockets: Vec<&str> = rig
                .map(|r| r.sockets.iter().map(|s| s.id.as_str()).collect())
                .unwrap_or_default();
            json!({
                "id": actor.id,
                "rig_id": actor.rig_id,
                "bones": bones,
                "sockets": sockets,
            })
        })
        .collect();
    json!({
        "scene_id": bundle.meta.id,
        "actors": actors,
    })
}

pub(crate) fn check_commands(
    bundle: Option<&VoxletWorldBundle>,
    commands: &[EffectCommand],
) -> EffectCheckReport {
    let mut ops: BTreeMap<String, usize> = BTreeMap::new();
    let mut kinds: BTreeMap<String, usize> = BTreeMap::new();
    let mut tracks = 0usize;
    let mut clip_ids: Vec<String> = Vec::new();
    let mut seen_clips: BTreeSet<String> = BTreeSet::new();
    let mut time_range: Option<[u64; 2]> = None;
    let mut referenced_actors: BTreeSet<String> = BTreeSet::new();
    let mut referenced_bones: BTreeSet<String> = BTreeSet::new();
    let mut referenced_sockets: BTreeSet<String> = BTreeSet::new();
    let mut world_anchors = 0usize;
    let mut has_post = false;

    let mut active_clips: BTreeSet<String> = BTreeSet::new();
    let mut has_light_field = false;
    let mut errors: Vec<String> = Vec::new();
    let mut warnings: Vec<String> = Vec::new();

    for (idx, cmd) in commands.iter().enumerate() {
        *ops.entry(json_tag(cmd, "op")).or_insert(0) += 1;
        if matches!(
            cmd,
            EffectCommand::Grade { .. }
                | EffectCommand::LightField { .. }
                | EffectCommand::LightSample { .. }
        ) {
            has_post = true;
        }

        match cmd {
            EffectCommand::Clear {} => {
                if !active_clips.is_empty() || has_light_field {
                    warnings.push(format!(
                        "effects[{idx}]: clear resets earlier commands in this array"
                    ));
                }
                active_clips.clear();
                has_light_field = false;
            }
            EffectCommand::Play {
                id,
                start_ms,
                tracks: clip_tracks,
            } => {
                if seen_clips.insert(id.clone()) {
                    clip_ids.push(id.clone());
                }
                if !active_clips.insert(id.clone()) {
                    warnings.push(format!(
                        "effects[{idx}]: play '{id}' replaces earlier clip '{id}' (use replace_clips to deduplicate)"
                    ));
                }
                tracks += clip_tracks.len();
                for track in clip_tracks {
                    *kinds.entry(json_tag(&track.effect, "kind")).or_insert(0) += 1;
                    let start = start_ms.saturating_add(u64::from(track.delay_ms));
                    let end = start.saturating_add(u64::from(track.duration_ms));
                    time_range = Some(match time_range {
                        Some([min_s, max_e]) => [min_s.min(start), max_e.max(end)],
                        None => [start, end],
                    });
                    record_anchor(
                        &track.at,
                        &mut referenced_actors,
                        &mut referenced_bones,
                        &mut referenced_sockets,
                        &mut world_anchors,
                    );
                    let endpoint = match &track.effect {
                        EffectKind::Beam { to, .. } => Some(to),
                        EffectKind::Field(field) => field.to.as_ref(),
                        _ => None,
                    };
                    if let Some(to) = endpoint {
                        record_anchor(
                            to,
                            &mut referenced_actors,
                            &mut referenced_bones,
                            &mut referenced_sockets,
                            &mut world_anchors,
                        );
                    }
                }
            }
            EffectCommand::Cancel { id } => {
                if !active_clips.remove(id) {
                    warnings.push(format!(
                        "effects[{idx}]: cancel '{id}' has no preceding play in this array"
                    ));
                }
            }
            EffectCommand::LightField { field } => {
                has_light_field = field.is_some();
            }
            EffectCommand::LightSample { .. } if !has_light_field => {
                warnings.push(format!(
                    "effects[{idx}]: lightSample has no preceding lightField in this array"
                ));
            }
            _ => {}
        }
    }

    if let Some(bundle) = bundle {
        for (idx, err) in voxlet_gpu::effects::check_schedule(bundle, commands) {
            errors.push(format!("effects[{idx}]: {err}"));
        }
    } else {
        warnings.push(
            "no scene loaded; pass --scene <bundle.vxc|scene.json> to validate pose bindings and parameters"
                .into(),
        );
    }

    let stats = json!({
        "commands": commands.len(),
        "ops": ops,
        "kinds": kinds,
        "tracks": tracks,
        "clip_ids": clip_ids,
        "time_range_ms": time_range,
        "referenced_actors": referenced_actors,
        "referenced_bones": referenced_bones,
        "referenced_sockets": referenced_sockets,
        "world_anchors": world_anchors,
        "has_post": has_post,
    });

    EffectCheckReport {
        ok: errors.is_empty(),
        scene_checked: bundle.is_some(),
        scene_id: bundle.map(|b| b.meta.id.clone()),
        stats,
        errors,
        warnings,
        scene_bindings: bundle.map(scene_bindings),
    }
}

pub(crate) fn report_json(
    report: &EffectCheckReport,
    commands: &[EffectCommand],
    written: Option<(&Path, usize)>,
) -> Value {
    json!({
        "ok": report.ok,
        "scene_checked": report.scene_checked,
        "scene_id": report.scene_id,
        "written_path": written.map(|(p, _)| p.display().to_string()),
        "bytes": written.map(|(_, bytes)| bytes),
        "stats": report.stats,
        "errors": report.errors,
        "warnings": report.warnings,
        "scene_bindings": report.scene_bindings,
        "commands": commands,
    })
}

pub fn run(args: &[String]) -> Result<(), String> {
    let mut inputs: Vec<PathBuf> = Vec::new();
    let mut scene_path: Option<String> = None;
    let mut use_example = false;
    let mut drop_ids: Vec<String> = Vec::new();
    let mut replace_clips = false;
    let mut shift_ms: Option<i64> = None;
    let mut out_path: Option<PathBuf> = None;
    let mut as_json = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--scene" => {
                i += 1;
                scene_path = Some(
                    args.get(i)
                        .ok_or("missing --scene <bundle.vxc | scene.json>")?
                        .to_string(),
                );
            }
            "--example" => use_example = true,
            "--drop-id" => {
                i += 1;
                drop_ids.push(
                    args.get(i)
                        .ok_or("missing --drop-id <clip_id>")?
                        .to_string(),
                );
            }
            "--replace-clips" => replace_clips = true,
            "--shift-ms" => {
                i += 1;
                let raw = args.get(i).ok_or("missing --shift-ms <i64>")?;
                shift_ms = Some(raw.parse::<i64>().map_err(|_| {
                    format!("invalid --shift-ms '{raw}' (expected signed integer ms)")
                })?);
            }
            "--out" | "-o" => {
                i += 1;
                out_path = Some(PathBuf::from(
                    args.get(i).ok_or("missing --out <file.json>")?,
                ));
            }
            "--json" => as_json = true,
            other if !other.starts_with('-') => inputs.push(PathBuf::from(other)),
            other => return Err(format!("unknown option '{other}'")),
        }
        i += 1;
    }

    if inputs.is_empty() && !use_example && scene_path.is_none() {
        return Err(
            "provide at least one <effects.json>, --example, or --scene <bundle.vxc | scene.json>"
                .into(),
        );
    }

    let bundle = scene_path
        .as_deref()
        .map(load_or_compile_world)
        .transpose()?;

    let mut commands = Vec::new();
    for path in &inputs {
        commands.extend(load_effects_file(path)?);
    }
    if use_example {
        commands.extend(example_commands(bundle.as_ref()));
    }

    let has_transforms = !drop_ids.is_empty() || replace_clips || shift_ms.is_some();
    let opts = TransformOptions {
        drop_ids,
        replace_clips,
        shift_ms,
    };
    commands = transform_commands(commands, &opts)?;

    let report = check_commands(bundle.as_ref(), &commands);

    if use_example
        && inputs.is_empty()
        && out_path.is_none()
        && !as_json
        && !has_transforms
        && report.ok
    {
        println!(
            "{}",
            serde_json::to_string_pretty(&commands).map_err(|e| e.to_string())?
        );
        return Ok(());
    }

    let written = if report.ok {
        if let Some(out) = &out_path {
            let bytes = save_effects_file(out, &commands)?;
            Some((out.as_path(), bytes))
        } else {
            None
        }
    } else {
        None
    };

    if as_json {
        println!(
            "{}",
            serde_json::to_string_pretty(&report_json(&report, &commands, written))
                .map_err(|e| e.to_string())?
        );
    } else {
        for warning in &report.warnings {
            println!("WARN: {warning}");
        }
        for error in &report.errors {
            eprintln!("ERROR: {error}");
        }
        if report.ok {
            let status = if report.scene_checked {
                format!(
                    "OK: {} effect command(s), {} track(s) checked against scene '{}'.",
                    report.stats["commands"],
                    report.stats["tracks"],
                    report.scene_id.as_deref().unwrap_or("")
                )
            } else {
                format!(
                    "OK: {} effect command(s), {} track(s) parsed (no scene binding check).",
                    report.stats["commands"], report.stats["tracks"]
                )
            };
            println!("{status}");
            if let Some((path, bytes)) = written {
                println!("Wrote {} ({bytes} bytes).", path.display());
            }
        }
    }

    if !report.ok {
        return Err(format!(
            "effects check failed ({} error(s))",
            report.errors.len()
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use voxlet_compiler::media::storage::ScratchDir;

    fn test_bundle() -> VoxletWorldBundle {
        let recipe = crate::commands::schema::lookup("pixel-grid").unwrap();
        let grid = serde_json::from_value((recipe.example)()).unwrap();
        let (bytes, _) = voxlet_compiler::craft_pixel_grid_to_vxc(&grid).unwrap();
        VoxletWorldBundle::decode_vxc(&bytes, &VoxletLimits::default()).unwrap()
    }

    #[test]
    fn example_glow_binds_to_scene_and_world() {
        let bundle = test_bundle();
        let scene_fx = example_commands(Some(&bundle));
        let report = check_commands(Some(&bundle), &scene_fx);
        assert!(report.ok, "{:?}", report.errors);
        assert!(report.scene_checked);
        assert_eq!(report.stats["commands"], 1);
        assert_eq!(report.stats["tracks"], 1);
        assert_eq!(report.stats["kinds"]["glow"], 1);
        assert_eq!(
            report.stats["referenced_actors"],
            json!([bundle.actors[0].id])
        );
        assert!(report.scene_bindings.is_some());

        let world_fx = example_commands(None);
        let world_report = check_commands(Some(&bundle), &world_fx);
        assert!(world_report.ok, "{:?}", world_report.errors);
        assert_eq!(world_report.stats["world_anchors"], 1);
    }

    #[test]
    fn check_commands_counts_and_binds_particle_field_destinations() {
        let bundle = test_bundle();
        let actor = &bundle.actors[0];
        let bone = &bundle
            .rigs
            .iter()
            .find(|r| r.id == actor.rig_id)
            .unwrap()
            .bones[0]
            .id;
        let report = |bone: &str| {
            let commands = parse_effects_value(&json!([{
                "op":"play", "id":"migration", "startMs":0,
                "tracks":[{
                    "durationMs":300, "color":0xAABBDD, "at":{"world":[1,2,3]},
                    "effect":{"kind":"field","count":64,"size":2,
                            "to":{"actor":actor.id,"bone":bone}}
                }]
            }]))
            .unwrap();
            check_commands(Some(&bundle), &commands)
        };
        let valid = report(bone);
        assert!(valid.ok, "{:?}", valid.errors);
        assert_eq!(valid.stats["world_anchors"], 1);
        assert_eq!(valid.stats["referenced_actors"], json!([actor.id]));
        assert_eq!(
            valid.stats["referenced_bones"],
            json!([format!("{}.{bone}", actor.id)])
        );
        let invalid = report("missing");
        assert!(!invalid.ok && invalid.errors[0].contains("missing"));
    }

    #[test]
    fn check_commands_reports_pose_binding_and_parameter_errors_without_gpu() {
        let bundle = test_bundle();
        let bad = parse_effects_value(&json!([
            {
                "op": "play",
                "id": "bad_actor",
                "startMs": 0,
                "tracks": [{
                    "durationMs": 500,
                    "at": { "actor": "missing_actor" },
                    "color": 0xff0000u32,
                    "effect": { "kind": "glow", "radius": 10.0 }
                }]
            },
            {
                "op": "play",
                "id": "bad_bone",
                "startMs": 100,
                "tracks": [{
                    "durationMs": 500,
                    "at": { "actor": bundle.actors[0].id, "bone": "no_such_bone" },
                    "color": 0x00ff00u32,
                    "effect": { "kind": "glow", "radius": 10.0 }
                }]
            },
            {
                "op": "play",
                "id": "bad_radius",
                "startMs": 100,
                "tracks": [{
                    "durationMs": 500,
                    "at": { "world": [0.0, 0.0, 0.0] },
                    "color": 0x0000ffu32,
                    "effect": { "kind": "glow", "radius": 0.0 }
                }]
            },
            {
                "op": "cancel",
                "id": "orphan"
            },
            {
                "op": "lightSample",
                "sample": { "time": 0.0, "emitters": [], "atmosphere": null }
            }
        ]))
        .unwrap();

        let report = check_commands(Some(&bundle), &bad);
        assert!(!report.ok);
        assert_eq!(report.errors.len(), 5);
        assert!(report.errors[0].contains("missing_actor"));
        assert!(report.errors[1].contains("no_such_bone"));
        assert!(report.errors[2].contains("radius"));
        assert!(report.errors[3].contains("orphan"));
        assert!(report.errors[4].contains("no light field"));
        assert!(report
            .warnings
            .iter()
            .any(|w| w.contains("cancel 'orphan'")));
        assert!(report.warnings.iter().any(|w| w.contains("lightSample")));
    }

    #[test]
    fn preflight_applies_cumulative_limits_and_releases_cancelled_instances() {
        let bundle = test_bundle();
        let clip = |id: &str| {
            json!({
                "op": "play", "id": id, "startMs": 0,
                "tracks": [{"durationMs": 1200, "at": {"world": [0,0,0]}, "color": 255,
                    "effect": {"kind":"field","count":40000,"size":2}}]
            })
        };
        let cmds = parse_effects_value(&json!([
            clip("a"), clip("b"), {"op":"cancel","id":"a"}, clip("b")
        ]))
        .unwrap();
        let check = check_commands(Some(&bundle), &cmds);
        assert_eq!(check.errors.len(), 1);
        assert!(check.errors[0].contains("effects[1]: effect instance limit"));
    }

    #[test]
    fn combine_drop_replace_and_shift_transforms() {
        let base = parse_effects_value(&json!([
            {
                "op": "play",
                "id": "a",
                "startMs": 100,
                "tracks": [{
                    "durationMs": 400,
                    "at": { "world": [0.0, 0.0, 0.0] },
                    "color": 0xff0000u32,
                    "effect": { "kind": "glow", "radius": 6.0 }
                }]
            },
            {
                "op": "play",
                "id": "b",
                "startMs": 200,
                "tracks": [{
                    "durationMs": 300,
                    "at": { "world": [1.0, 0.0, 0.0] },
                    "color": 0x00ff00u32,
                    "effect": { "kind": "glow", "radius": 8.0 }
                }]
            },
            {
                "op": "play",
                "id": "a",
                "startMs": 300,
                "tracks": [{
                    "durationMs": 500,
                    "at": { "world": [2.0, 0.0, 0.0] },
                    "color": 0x0000ffu32,
                    "effect": { "kind": "glow", "radius": 12.0 }
                }]
            },
            {
                "op": "clock",
                "timeMs": 250
            },
            {
                "op": "clear"
            },
            {
                "op": "play",
                "id": "a",
                "startMs": 400,
                "tracks": [{
                    "durationMs": 200,
                    "at": { "world": [3.0, 0.0, 0.0] },
                    "color": 0xffffffu32,
                    "effect": { "kind": "glow", "radius": 4.0 }
                }]
            }
        ]))
        .unwrap();

        let transformed = transform_commands(
            base.clone(),
            &TransformOptions {
                drop_ids: vec!["b".into()],
                replace_clips: true,
                shift_ms: Some(-50),
            },
        )
        .unwrap();

        let value = serde_json::to_value(&transformed).unwrap();
        let arr = value.as_array().unwrap();
        assert_eq!(arr.len(), 4);
        assert_eq!(arr[0]["id"], "a");
        assert_eq!(arr[0]["startMs"], 250);
        assert_eq!(arr[0]["tracks"][0]["color"], 0x0000ffu32);
        assert_eq!(arr[1]["op"], "clock");
        assert_eq!(arr[1]["timeMs"], 200);
        assert_eq!(arr[2]["op"], "clear");
        assert_eq!(arr[3]["id"], "a");
        assert_eq!(arr[3]["startMs"], 350);

        let underflow = transform_commands(
            base,
            &TransformOptions {
                shift_ms: Some(-200),
                ..Default::default()
            },
        );
        assert!(underflow.unwrap_err().contains("overflows u64"));
    }

    #[test]
    fn save_effects_file_enforces_write_once_and_json_extension() {
        let dir = ScratchDir::new(&std::env::temp_dir()).unwrap();
        let fx = example_commands(None);
        let bad_ext = dir.path().join("fx.txt");
        assert!(save_effects_file(&bad_ext, &fx).is_err());

        let out = dir.path().join("fx.json");
        let n1 = save_effects_file(&out, &fx).unwrap();
        let n2 = save_effects_file(&out, &fx).unwrap();
        assert_eq!(n1, n2);

        let different = transform_commands(
            fx,
            &TransformOptions {
                shift_ms: Some(10),
                ..Default::default()
            },
        )
        .unwrap();
        assert!(save_effects_file(&out, &different).is_err());
    }

    #[test]
    fn cli_run_refuses_to_write_invalid_effects_and_writes_valid_example() {
        let dir = ScratchDir::new(&std::env::temp_dir()).unwrap();
        let bundle = test_bundle();
        let scene_path = dir.path().join("scene.vxc");
        fs::write(&scene_path, bundle.encode_vxc().unwrap()).unwrap();

        let bad_in = dir.path().join("bad.json");
        fs::write(
            &bad_in,
            serde_json::to_vec_pretty(&json!([{
                "op": "play",
                "id": "bad",
                "startMs": 0,
                "tracks": [{
                    "durationMs": 200,
                    "at": { "actor": "missing" },
                    "color": 0xff0000u32,
                    "effect": { "kind": "glow", "radius": 8.0 }
                }]
            }]))
            .unwrap(),
        )
        .unwrap();
        let rejected_out = dir.path().join("should_not_exist.json");
        let bad_args = vec![
            bad_in.display().to_string(),
            "--scene".into(),
            scene_path.display().to_string(),
            "--out".into(),
            rejected_out.display().to_string(),
            "--json".into(),
        ];
        assert!(run(&bad_args).is_err());
        assert!(!rejected_out.exists());

        let good_out = dir.path().join("glow.json");
        let good_args = vec![
            "--example".into(),
            "--scene".into(),
            scene_path.display().to_string(),
            "--shift-ms".into(),
            "-0".into(),
            "--out".into(),
            good_out.display().to_string(),
            "--json".into(),
        ];
        run(&good_args).unwrap();
        let loaded = load_effects_file(&good_out).unwrap();
        assert_eq!(loaded.len(), 1);
    }
}
