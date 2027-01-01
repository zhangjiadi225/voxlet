//! An explicitly selected, rigid rest copy is a separate product from an
//! animation-preserving editable import. Only the latter is attempted by default.
use super::editable_report;
use serde::Deserialize;
use serde_json::{json, Value};
use std::{collections::BTreeSet, path::Path};
use voxlet_compiler::media::storage::ScratchDir;
use voxlet_compiler::pipelines::mesh::{AuthoringMesh, StaticPart};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::commands) struct Selection {
    source_content_id: String,
    parts: Vec<StaticPart>,
}

pub(in crate::commands) fn inspect_or_copy(
    id: &str,
    loaded: AuthoringMesh,
    resolution: u16,
    max_surfels: Option<usize>,
    selection: Option<Selection>,
    destination: Option<&Path>,
) -> Result<Value, String> {
    if !(16..=384).contains(&resolution) || max_surfels.is_some_and(|n| n < 256) {
        return Err("expected resolution 16..384 and a surface budget of at least 256".into());
    }
    if id.trim().is_empty() || matches!(id, "." | "..") || id.contains(['/', '\\', ':', '\0']) {
        return Err("expected a single nonempty asset identifier".into());
    }
    let inventory = loaded.static_inventory();
    let mut result = json!({"kind":"mesh_editability","id":id,"resolution":resolution,
        "static_inventory":inventory,"loaded":false});
    let model = if let Some(plan) = selection {
        if inventory.nodes.is_empty() {
            return Err(
                "static_parts needs a .glb or .vrm with mesh nodes in the active scene".into(),
            );
        }
        if plan.source_content_id != inventory.source_content_id {
            return Err(
                "static_parts source_content_id mismatch, inspect the original mesh again".into(),
            );
        }
        let used: BTreeSet<_> = plan
            .parts
            .iter()
            .flat_map(|p| p.nodes.iter().copied())
            .collect();
        let discarded: Vec<_> = inventory
            .nodes
            .iter()
            .filter_map(|n| (!used.contains(&n.node_idx)).then_some(n.node_idx))
            .collect();
        let relit: Vec<_> = inventory
            .nodes
            .iter()
            .filter_map(|n| (used.contains(&n.node_idx) && n.unlit_material).then_some(n.node_idx))
            .collect();
        let repeated: Vec<_> = inventory
            .nodes
            .iter()
            .filter_map(|n| (used.contains(&n.node_idx) && n.non_repeat_wrap).then_some(n.node_idx))
            .collect();
        result["kind"] = json!("mesh_static_parts");
        result["static_copy"] = json!({"parts":plan.parts, "omitted_nodes":discarded,
            "relit_unlit_nodes":relit,"changed_wrap_nodes":repeated,
            "binding":"rigid_per_selected_part","preserves_source_rig":false,
            "preserves_source_animations":false});
        loaded.static_parts(&plan.parts)?
    } else {
        if destination.is_some() {
            return Err(
                "standalone editable output requires an explicit static_parts selection".into(),
            );
        }
        loaded
    };
    let report = |dir| editable_report(id, &model, resolution, max_surfels, dir);
    result["editable"] = if let Some(dir) = destination {
        if dir.file_name().is_none()
            || dir.as_os_str().to_string_lossy().trim().is_empty()
            || dir.is_symlink()
        {
            return Err("use a fresh directory for the static copy".into());
        }
        if dir.join("entity-build.json").exists() {
            // Preserve the normal retry report and never merge two projects.
            report(Some(dir))?
        } else {
            if dir.exists()
                && std::fs::read_dir(dir)
                    .map_err(|e| e.to_string())?
                    .next()
                    .is_some()
            {
                return Err("use a fresh directory for the static copy".into());
            }
            // Keep an interrupted first import out of the destination.
            let scratch = ScratchDir::new(dir.parent().ok_or("missing project parent")?)
                .map_err(|e| e.to_string())?;
            let mut status = report(Some(scratch.path()))?;
            if status.get("out").is_some() {
                scratch.publish(dir).map_err(|e| e.to_string())?;
                status["out"] = json!(dir);
            }
            status
        }
    } else {
        report(None)?
    };
    Ok(result)
}
