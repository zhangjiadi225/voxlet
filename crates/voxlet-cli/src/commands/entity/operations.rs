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
        if request["mode"] == "compose" {
            return super::scene::compose(path, request);
        }
        if request["mode"] == "split" {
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
                json!({"mode":create.mode,"revision":create.source.revision()?,"build":index.build}),
            );
        }
        let command: Command = serde_json::from_value(request).map_err(|e| e.to_string())?;
        let entry = Index::apply(path, &command)?;
        let index = Index::open(path)?;
        let result = if entry.trial.is_some() {
            Some(index.trial_result(path, &command.operation_id)?)
        } else {
            None
        };
        let current = index.current(path)?;
        let snapshot = if entry.state == voxlet_authoring::repository::State::Draft {
            index.draft(path, &command.operation_id)?
        } else {
            current.clone()
        };
        let policy = index.policy_for(&snapshot)?;
        return Ok(json!({"operation_id":command.operation_id,"entry":entry,
            "configured":!policy.rules.is_empty(),"checks_passed":snapshot.report.passed(),"approved_actions":current.approved_actions(),
            "tracks":result.as_ref().map(|t|&t["tracks"]),
            "active_revision":current.report.revision,"stop":result.as_ref().map(|v|&v["stop"]),
            "attempts":result.as_ref().map(|v|&v["attempts"]),"visual_review":policy.needs_review()}));
    }
    let op = request["op"].as_str().ok_or("missing query op")?;
    if matches!(op, "scene" | "scene_render") {
        if draft.is_some() {
            return Err("a saved scene is already pinned".into());
        }
        return if op == "scene_render" {
            super::review::compare(path, request)
        } else {
            super::scene::inspect(path, request)
        };
    }
    if op == "regions" {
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
    if op == "trial" {
        return Index::open(path)?.trial_result(
            path,
            request["operation_id"]
                .as_str()
                .ok_or("missing operation_id")?,
        );
    }
    if op == "history" {
        let index = Index::open(path)?;
        return Ok(
            json!({"active_revision":index.current(path)?.report.revision,"history":index.repository.history,"operations":index.repository.operations}),
        );
    }
    if path.is_file() && path.file_name().is_none_or(|n| n != "entity-build.json") {
        if draft.is_some() {
            return Err("draft inspection requires a repository directory".into());
        }
        let source = load_document(path)
            .map_err(|e| e.to_string())?
            .ok_or("expected an entity v2 source")?;
        let query: Query = serde_json::from_value(request).map_err(|e| e.to_string())?;
        return query.run(&source, &Policy::default());
    }
    let root = if path.is_dir() {
        path
    } else {
        path.parent().unwrap_or(Path::new("."))
    };
    let (build, policy) = read_build(root, draft)?;
    if op == "artifacts" {
        return Ok(json!({"draft":draft,"build":build}));
    }
    if op == "render" {
        return super::review::render(
            root,
            &build,
            serde_json::from_value(request).map_err(|e| e.to_string())?,
        );
    }
    let info = build
        .representations
        .values()
        .next()
        .and_then(|r| r.asset.as_ref())
        .ok_or("missing v2 source metadata")?;
    let source: Document = storage::read_json(
        &storage::local_path(root, &format!("sources/{}.json", info.revision))
            .map_err(|e| e.to_string())?,
    )
    .map_err(|e| format!("editable source unavailable: {e}"))?;
    if source.revision()? != info.revision {
        return Err("stale source".into());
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
    Ok(result)
}

fn read_build(root: &Path, draft: Option<&str>) -> Result<(EntityBuildReport, Policy), String> {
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
        return Ok((snapshot.build, policy));
    }
    let build: EntityBuildReport = serde_json::from_value(raw).map_err(|e| e.to_string())?;
    for rep in build.representations.values() {
        rep.verify(root).map_err(|e| e.to_string())?;
    }
    Ok((build, Policy::default()))
}
