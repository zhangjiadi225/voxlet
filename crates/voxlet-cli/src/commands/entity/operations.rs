//! CLI and agent entry points share this dispatch. A read never borrows the live MCP simulation.
use super::{load_document, EntityBuildReport};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
};
use voxlet_authoring::{
    guard::Policy,
    identity::{ActionMatch, NamedTarget},
    query::Query,
    repository::{catalog::Search, Command, Index},
};
use voxlet_compiler::{entity::Document, media::storage};

pub fn run(edit: bool, args: &[String]) -> Result<(), String> {
    let path = Path::new(args.first().ok_or("expected source or entity directory")?);
    let mut draft = None;
    let mut request = None;
    let mut iter = args[1..].iter();
    while let Some(option) = iter.next() {
        match option.as_str() {
            "--draft" => draft = Some(iter.next().ok_or("missing operation ID")?.as_str()),
            "--request" => {
                let raw = iter.next().ok_or("expected JSON or a JSON file")?;
                let data = if raw.trim_start().starts_with('{') {
                    raw.clone()
                } else {
                    fs::read_to_string(raw).map_err(|e| e.to_string())?
                };
                request = Some(serde_json::from_str(&data).map_err(|e| e.to_string())?);
            }
            _ => return Err(format!("unknown entity option {option}")),
        }
    }
    let result = dispatch(
        edit,
        path,
        request.unwrap_or_else(|| json!({"op":"describe"})),
        draft,
    )?;
    println!(
        "{}",
        serde_json::to_string_pretty(&result).map_err(|e| e.to_string())?
    );
    Ok(())
}

pub fn dispatch(
    edit: bool,
    path: &Path,
    request: Value,
    draft: Option<&str>,
) -> Result<Value, String> {
    if edit {
        if draft.is_some() {
            return Err("edit takes operation_id in its request".into());
        }
        if request["mode"]
            .as_str()
            .is_some_and(|mode| mode.starts_with("world_"))
        {
            let edit: voxlet_authoring::repository::WorldEdit =
                serde_json::from_value(request).map_err(|e| e.to_string())?;
            return edit.apply(path);
        }
        if request["mode"] == "drawing" {
            let mut drawing = request;
            drawing.as_object_mut().unwrap().remove("mode");
            let work: voxlet_compiler::pipelines::sprite::drawing::Drawing =
                serde_json::from_value(drawing).map_err(|e| e.to_string())?;
            return work.run(path);
        }
        if request["mode"] == "compose" {
            return super::scene::compose(path, request);
        }
        if matches!(request["mode"].as_str(), Some("split" | "identity_import")) {
            return super::split::create(path, request);
        }
        if request["mode"] == "adopt" {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Adopt {
                mode: String,
                directory: String,
                output: String,
                revision: String,
                #[serde(default)]
                policy: Policy,
            }
            let req: Adopt = serde_json::from_value(request).map_err(|e| e.to_string())?;
            let local = |s: &str| storage::local_path(path, s).map_err(|e| e.to_string());
            let index = Index::adopt(
                &local(&req.directory)?,
                &req.revision,
                &local(&req.output)?,
                req.policy,
            )?;
            return Ok(
                json!({"mode":req.mode,"revision":req.revision,"output":req.output,"build":index.build}),
            );
        }
        if request["mode"] == "create" {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Create {
                mode: String,
                source: Document,
                #[serde(default)]
                policy: Policy,
            }
            let create: Create = serde_json::from_value(request).map_err(|e| e.to_string())?;
            let index = Index::create(path, &create.source, create.policy)?;
            return Ok(
                json!({"mode":create.mode,"capabilities":voxlet_authoring::portable::capabilities(),"revision":create.source.revision()?,"build":index.build}),
            );
        }
        let command: Command = serde_json::from_value(request).map_err(|e| e.to_string())?;
        let (entry, work) = Index::apply_with_work(path, &command)?;
        let index = Index::open(path)?;
        let summary = if entry.trial.is_some() {
            index.trial_summary(path, &command.operation_id)?
        } else {
            Default::default()
        };
        let current = index.current(path)?;
        let is_draft = entry.state == voxlet_authoring::repository::State::Draft;
        let snapshot = if is_draft {
            index.draft(path, &command.operation_id)?
        } else {
            current.clone()
        };
        let policy = index.policy_for(&snapshot)?;
        let mut response = json!({"operation_id":command.operation_id,"entry":entry,
            "schema_version":current.build.schema_version,"candidate_schema_version":is_draft.then_some(snapshot.build.schema_version),
            "configured":!policy.rules.is_empty(),"checks_passed":snapshot.report.passed(),"approved_actions":current.approved_actions(),
            "work":work,"active_revision":current.report.revision,"active_generation":index.repository.history.len(),"visual_review":policy.needs_review()});
        response["trial_work"] = summary.work;
        response["tracks"] = summary.tracks;
        response["stop"] = summary.stop;
        response["attempts"] = summary.attempts;
        if let Some(revision) = current.calibration_revision.as_ref() {
            response["calibration_revision"] = json!(revision);
        }
        for (key, value) in [
            ("joint_impacts", summary.joint_impacts),
            ("calibration_audit", summary.calibration_audit),
            ("shape_summary", summary.shape_summary),
            ("identity_summary", summary.identity_summary),
        ] {
            if let Some(value) = value {
                response[key] = value;
            }
        }
        return Ok(response);
    }
    let mut request = request;
    // Guard identity_catalog and identity_match before any field stripping so unknown keys like `map` are rejected.
    if request["op"] == "identity_catalog" {
        if draft.is_some() {
            return Err("identity_catalog reads saved history without a draft".into());
        }
        let obj = request
            .as_object()
            .ok_or("identity_catalog expects a JSON object")?;
        let target = match obj.len() {
            1 => None,
            2 => {
                let raw = obj
                    .get("target")
                    .ok_or("identity_catalog takes only op and optional target")?;
                Some(
                    serde_json::from_value::<NamedTarget>(raw.clone())
                        .map_err(|e| e.to_string())?,
                )
            }
            _ => return Err("identity_catalog takes only op and optional target".into()),
        };
        return Index::identity_catalog(path, target.as_ref());
    }
    if request["op"] == "identity_match" {
        if draft.is_some() {
            return Err("identity_match reads saved history without a draft".into());
        }
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct IdentityMatch {
            #[serde(rename = "op")]
            _op: String,
            revision: String,
            matching: ActionMatch,
        }
        let req: IdentityMatch = serde_json::from_value(request).map_err(|e| e.to_string())?;
        return Index::identity_match(path, &req.revision, &req.matching);
    }
    let map = if request["op"] == "probe_region" {
        match request.as_object_mut().and_then(|q| q.remove("map")) {
            None => false,
            Some(Value::Bool(enabled)) => enabled,
            _ => return Err("probe_region map expects a boolean".into()),
        }
    } else {
        false
    };
    let op = request["op"].as_str().ok_or("missing query op")?;
    if op == "shape_math" && path == Path::new("-") {
        let query: Query = serde_json::from_value(request).map_err(|e| e.to_string())?;
        let Query::ShapeMath {
            task,
            revision: None,
        } = query
        else {
            return Err("standalone geometry takes no revision".into());
        };
        if draft.is_some() {
            return Err("standalone geometry takes no draft".into());
        }
        return Ok(json!({"evidence":task.geometry()?}));
    }
    if matches!(op, "preview_cpu" | "budget") {
        return super::preview::inspect(path, request, draft);
    }
    if op == "world_preview" {
        if draft.is_some() {
            return Err("world_preview uses the saved scene directory".into());
        }
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Check {
            #[serde(rename = "op")]
            _op: String,
            base_scene_id: String,
            edit: voxlet_authoring::repository::PreviewEdit,
        }
        let check: Check = serde_json::from_value(request).map_err(|e| e.to_string())?;
        let (live, cast, _) =
            voxlet_authoring::repository::LiveWorld::open(path, None, None, None)?;
        if check.base_scene_id != live.mounted().id() {
            return Err("stale base_scene_id".into());
        }
        let plan = live.prepare(&cast.actors, check.edit)?;
        return Ok(
            json!({"base_scene_id":live.mounted().id(),"plan":plan.summary(),"approval_evidence":false}),
        );
    }
    if op == "world_delta" {
        let base = request["base_scene_id"]
            .as_str()
            .ok_or("world_delta requires base_scene_id")?;
        if draft.is_some() || request != json!({"op":"world_delta","base_scene_id":base}) {
            return Err("world_delta takes only the scene directory and base_scene_id".into());
        }
        return voxlet_authoring::scene::Scene::world_delta(path, base);
    }
    if matches!(op, "world_sites" | "world_changes") {
        if draft.is_some() {
            return Err("use the saved scene directory without an entity draft".into());
        }
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Recording {
            scene_id: String,
            events: Vec<voxlet_authoring::playback::RecordedInputEvent>,
        }
        #[derive(Deserialize)]
        #[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
        enum Read {
            WorldSites {
                #[serde(default)]
                filter: voxlet_authoring::scene::SiteQuery,
                #[serde(default)]
                time_ms: u32,
                camera: Option<String>,
                recording: Option<Recording>,
            },
            WorldChanges {
                index: Option<usize>,
            },
        }
        use voxlet_authoring::scene::Scene;
        return match serde_json::from_value(request).map_err(|e| e.to_string())? {
            Read::WorldSites {
                filter,
                time_ms,
                camera,
                recording,
            } => match recording {
                Some(_) if camera.is_some() => Err("use camera_view events for a recording".into()),
                Some(recording) => Scene::recorded_sites(
                    path,
                    &recording.scene_id,
                    &filter,
                    time_ms,
                    &recording.events,
                ),
                None => Scene::world_sites(path, &filter, time_ms, camera.as_deref()),
            },
            Read::WorldChanges { index } => Scene::world_changes(path, index),
        };
    }
    if op == "world_history" {
        if draft.is_some() || request != json!({"op":"world_history"}) {
            return Err("world_history takes only the scene directory".into());
        }
        return voxlet_authoring::scene::Scene::world_history(path);
    }
    if matches!(op, "scene" | "scene_render") {
        if draft.is_some() {
            return Err("a saved scene is already pinned".into());
        }
        return super::scene::query(path, request);
    }
    if request.get("preview").is_some() {
        return Err("preview requires scene, scene_render, preview_cpu or budget".into());
    }
    if matches!(op, "regions" | "sprite_plan") {
        if draft.is_some() {
            return Err("region inputs must be raster files".into());
        }
        return super::regions::inspect(path, request);
    }
    if op == "find" {
        let filter: Search =
            serde_json::from_value(request.get("filter").cloned().unwrap_or_else(|| json!({})))
                .map_err(|e| e.to_string())?;
        return Ok(json!(filter.scan(path)?));
    }
    if op == "identity_draft" {
        let id = draft.ok_or("identity_draft requires a pending entity draft")?;
        request
            .as_object_mut()
            .ok_or("expected an identity request")?
            .remove("op");
        let input = serde_json::from_value(request).map_err(|e| e.to_string())?;
        return Index::identity_draft(path, id, &input);
    }
    if op == "identity_bindings" {
        if draft.is_some() {
            return Err("identity_bindings reads saved history without a draft".into());
        }
        let obj = request
            .as_object()
            .ok_or("identity_bindings expects a JSON object")?;
        let generation = match obj.len() {
            1 => None,
            2 => {
                let raw = obj
                    .get("generation")
                    .ok_or("identity_bindings takes only op and optional generation")?;
                let n = raw
                    .as_u64()
                    .and_then(|v| usize::try_from(v).ok())
                    .filter(|&v| v >= 1)
                    .ok_or("generation must be a 1-based positive integer")?;
                Some(n)
            }
            _ => return Err("identity_bindings takes only op and optional generation".into()),
        };
        return Index::identity_bindings(path, generation);
    }
    if op == "trial" {
        return Index::open(path)?.trial_result(
            path,
            request["operation_id"]
                .as_str()
                .ok_or("missing operation_id")?,
        );
    }
    if op == "calibration_deviation" {
        return super::review::calibration_deviation(path, request, draft);
    }
    if op == "history" {
        let index = Index::open(path)?;
        let current = index.current(path)?;
        return Ok(
            json!({"capabilities":voxlet_authoring::portable::capabilities(),"active_revision":current.report.revision,
                "generation":index.repository.history.len(),
                "calibration_revision":current.calibration_revision,"history":index.repository.history,"operations":index.repository.operations}),
        );
    }
    let root = if path.is_dir() {
        path
    } else {
        path.parent().unwrap_or(Path::new("."))
    };
    let finish = |result| {
        if map {
            super::regions::particle_map(root, result)
        } else {
            Ok(result)
        }
    };
    if path.is_file() && path.file_name().is_none_or(|n| n != "entity-build.json") {
        if draft.is_some() {
            return Err("draft inspection requires a repository directory".into());
        }
        let source = load_document(path)
            .map_err(|e| {
                if path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("vxc")) {
                    "A .vxc bundle is for playback. Use check or voxlet_load_scene to inspect it. Editing requires the entity project directory or original entity JSON.".to_owned()
                } else {
                    e.to_string()
                }
            })?
            .ok_or("expected an editable entity source")?;
        let query: Query = serde_json::from_value(request).map_err(|e| e.to_string())?;
        return finish(query.run(&source, &Policy::default())?);
    }
    let (build, policy, calibration_revision) = read_build(root, draft)?;
    if op == "artifacts" {
        return Ok(json!({"draft":draft,"build":build}));
    }
    if op == "render" {
        return super::review::render(
            root,
            &build,
            calibration_revision,
            serde_json::from_value(request).map_err(|e| e.to_string())?,
        );
    }
    let info = build
        .representations
        .values()
        .next()
        .and_then(|r| r.asset.as_ref())
        .ok_or("missing editable source metadata")?;
    let source = Document::read_source(root, &info.revision)
        .map_err(|e| format!("editable source unavailable: {e}"))?;
    if build.schema_version != source.schema_version || build.entity_id != source.entity_id {
        return Err("source and build identities disagree".into());
    }
    let query: Query = serde_json::from_value(request).map_err(|e| e.to_string())?;
    let mut result = query.with_products(&source, &policy, |key| {
        let Some(rep) = build.representations.get(key) else {
            return Ok(None);
        };
        let asset = rep.asset.as_ref().ok_or("missing artifact identity")?;
        if asset.revision != info.revision || asset.dependency != source.dependency(key)? {
            return Err("stale representation".into());
        }
        Ok(Some((
            asset.artifact.clone(),
            voxlet_authoring::repository::load_product(root, rep)?,
        )))
    })?;
    result["draft"] = json!(draft);
    finish(result)
}

pub(super) fn read_build(
    root: &Path,
    draft: Option<&str>,
) -> Result<(EntityBuildReport, Policy, Option<String>), String> {
    let path: PathBuf =
        storage::local_path(root, "entity-build.json").map_err(|e| e.to_string())?;
    let raw: Value = storage::read_json(&path).map_err(|e| e.to_string())?;
    if draft.is_some() || raw.get("repository").is_some() {
        let index: Index = serde_json::from_value(raw).map_err(|e| e.to_string())?;
        let snapshot = match draft {
            Some(id) => index.draft(root, id)?,
            None => index.current(root)?,
        };
        snapshot.verify(root)?;
        let policy = index.policy_for(&snapshot)?;
        return Ok((snapshot.build, policy, snapshot.calibration_revision));
    }
    let build: EntityBuildReport = serde_json::from_value(raw).map_err(|e| e.to_string())?;
    for rep in build.representations.values() {
        rep.verify(root).map_err(|e| e.to_string())?;
    }
    Ok((build, Policy::default(), None))
}
