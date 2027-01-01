#[cfg(test)]
mod identity;
mod images;

use super::{tool_error, tool_text_ok};
use crate::commands::entity::operations::dispatch;
use serde_json::{json, Value};
use std::path::Path;

pub(super) const NAMES: [&str; 2] = ["voxlet_entity_query", "voxlet_entity_edit"];

pub(super) fn definitions() -> [Value; 2] {
    [
        json!({"name":NAMES[0],"description":"Read source, checks, motion, regions or rendered evidence. For complex shapes use op shape_math with task.kind guide for worked inputs, form for static proportions, layer_profile for rest alpha spans and masks, section_fit for held-out widths, multiview for fitted landmarks and sections, loft for surfaces, project and warp for drawings, profile and symmetry for source measurements, deform for morph proposals, coupling for two scalar morph ranges, coordination for many controls across posed markers and registered drawings, posed for animated gaps and transport to follow source samples across two poses or pull world-space goals back into local controls. Pass request.revision to pin source reads. Use preview_cpu for an unlit PNG, budget for size and particle warnings, world_history on a saved directory for the active scene and revision, world_sites to find named uses and occupants, world_changes for a published transition, world_delta for a patch against a mounted base_scene_id. Use sprite_plan on a sheet to propose a grid, clips and anchors before confirming regions. Multi-frame render includes a labeled sheet of up to 8 evenly spaced frames. Inspect omitted frames with image_index. Compare the active revision and a draft with the same action, times and views. Use history for active and calibration revisions, calibration_deviation with fitting_mode=true to exclude holdouts while fitting, probe_region to resolve part and point IDs, and trial with operation_id to read a stored audit. Use identity_catalog (omit draft) to list accepted named targets, or pass exact target {name,group} to inspect source appearance and partition metadata (tile-local cell_bounds, drawing_aliases and surface_aliases). Read identity_bindings before partitioning; never guess pending or missing targets. Use identity_match (omit draft; check capabilities.identity_action_match) with matching {identity_id,target:{name,group},destinations:[{name,action,beat}]} (no destination cells) to verify unique cross-action evidence (shared_frame, shared_tile, or unique_patch) from an accepted target; when ready, it returns match_id and relay-ready members. See voxlet://schemas/entity-query.",
            "inputSchema":{"type":"object","required":["path","request"],"additionalProperties":false,
            "properties":{"path":{"type":"string","description":"Use - for standalone shape_math. Entity directory, library for find, source JSON, a local image for sprite_plan or regions, saved scene directory for scene/scene_render, or library root for request.preview."},
                "draft":{"type":"string","description":"Optional pending entity operation ID. Omit draft when using request.preview."},
                "image_index":{"type":"integer","minimum":0,"description":"Attach one original PNG by zero-based frames index. For scene_render use 0 for image, 1 for reference."},
                "expected_revision":{"type":"string","description":"For render, require the entity revision returned by a previous query."},
                "expected_artifact":{"type":"string","description":"Check the selected original against its image.artifact."},
                "expected_image_id":{"type":"string","description":"Check the selected original against its image.image_id."},
                "request":crate::commands::schema::query_schema()}}}),
        json!({"name":NAMES[1],"description":"Create, adopt or compose projects. For large corrective shapes stage shape_trial with operation_id, base_revision and tasks from the shape_math guide. Use form with an explicit drawing or surface target before motion, warp with drawing, loft with attach, or deform with a new name. Opt-in form target kind coverage (check capabilities.identity_form_coverage) uses the same fields as drawing with Linear sampling for mixed-contributor identity; conflicting mixed ownership becomes pending. Review shape_summary before acceptance. Use split with segments for labelled layers. Use drawing in a working directory with sprite_plan source_id to guide, repair or share a local sheet. For world_trial, world_discard, world_accept, world_restore and world_compact use the library root with the base_revision from world_history. Use site_edits in world_trial to place, claim, release or remove named sites. Use world_identity_trial at the library root with scene, base_revision from world_history, operation_id and identity_edit {actor,scope:\"actor\"|\"asset\",base_generation,identity_id,target,edit} (using source identity_catalog generation/identity_id; actor scope clones a shared alias for that actor only, asset scope edits all actors sharing that alias); finish or roll back with ordinary world_accept, world_discard or world_restore, including private reviews (review_required). Try particle, joint or timed edits, repair, discard or restore. Use propose_calibration with the current revisions, scoped edits, rationale and budget to stage a draft. Missing evidence keeps it ineligible. Calibration proposals require separate human acceptance through the CLI. Use identity_partition with operation_id, base_revision, base_generation, identity_id, exact target {name,group} and groups to split a verified identity_bindings group into 2+ groups covering its cells and particles exactly once, then refresh identity_catalog pins. Use identity_link (check capabilities.identity_action_match) with operation_id, base_revision, base_generation, matching and the exact match_id from a ready identity_match report to atomically write metadata-only cross-action links without a draft or overwrites, then refresh identity_catalog pins and edit across actions with existing identity_trial relay using the reported members. Stage identity_trial with operation_id, base_revision, base_generation, identity_id, exact target {name,group}, and edit {kind:paint,rgb:[r,g,b]} or deform (e.g. {\"kind\":\"deform\",\"drawing\":{\"delta\":[1,0],\"shear_x\":1}}). Deform moves static __rest beat 0 in one or both domains (nearest canvas px, y down; patch-local named points, z up; nonzero shear_x adds extra offset at bottom and transforms normals and equal-area radii), requiring at least one moved position per supplied side and protecting aliases and occupied ink. Never guess pending or missing targets. Preview and inspect identity_summary (changed_cells, changed_particles, shared 3D and also_affected) and checks before accept. Opt-in flow (check capabilities.identity_trial; same pins/explicit accept) {\"kind\":\"flow\",\"drawing\":{\"delta\":[1,0],\"radius\":4},\"surface\":{\"delta\":[1,0,0],\"radius\":4,\"spacing\":1.1}}: smooth falloff on connected unbound neighbors vs exact deform (fixed silhouette, protected other groups); surface spacing: one midpoint per stretched same-material supported edge; check identity_summary.flow. Opt-in adapt (check capabilities.identity_trial; same base_revision/base_generation/identity_id pins and explicit accept) {\"kind\":\"adapt\",\"surface\":{\"radius\":4,\"spacing\":1,\"passes\":6,\"repair_gaps\":false,\"delta\":[0,0,0]}}: bounded local surface split/merge passes (default passes 6, 1..=6, stops after an empty pass; optional delta and flow drawing; opt-in local repair_gaps default false); preview identity_summary.adapt (passes, moved_points, followers, split_points, merged_points, repaired_gaps, points_before, points_after, stable; if stable=false the cap was reached, do not automatically reapply motion) and checks before accept. Opt-in coordinate (check capabilities.identity_trial; same base_revision/base_generation/identity_id pins, explicit accept or discard) {\"kind\":\"coordinate\",\"members\":[{\"name\":\"rest\",\"group\":\"right\"}],\"drawing\":{\"delta\":[1,0],\"radius\":4},\"surface\":{\"delta\":[1,0,0],\"radius\":4,\"spacing\":1.1,\"max_strain\":0.5}}: primary target plus nonempty distinct confirmed members (never merges identities) with at least one control; same static __rest beat 0, same part/reps, disjoint addresses, no requested-domain aliases, one surface patch; preserves unselected pins and rejects atomically if any moved surface link loses support or exceeds max_strain (default 0.5, 0..=1); preview identity_summary.coordinate (members, checked_links, max_observed_strain), also_affected and checks before accept or discard. Opt-in relay (check capabilities.identity_trial; same pins, explicit accept or discard) {\"kind\":\"relay\",\"members\":[{\"name\":\"wave\",\"group\":\"spot\"}],\"rgb\":[30,60,90]}: primary target plus nonempty distinct confirmed members on same part/reps with distinct effective drawing beats and the exact same nonempty particle set (no nonparticipant aliases, duplicate beats or no-op); applies rgb once per drawing and once to shared surface preserving alpha/locks; preview identity_summary.relay (members, drawings_changed), also_affected and checks before accept or discard. For a new project, opt-in mode identity_import takes non-tiled split input and regions [{part,group,rect?}] (optional sampled [x,y,w,h] after max_edge) for unconfirmed static REST suggestions only. Call save_identity only after comparing same-source evidence, identity_import.tables and unconfirmed. Never infer from independent mesh or occlusion. See voxlet://schemas/entity-edit.",
            "inputSchema":{"type":"object","required":["path","request"],"additionalProperties":false,
            "properties":{"path":{"type":"string","description":"Versioned entity directory, library for compose or adopt, or working directory for drawing."},
                "request":crate::commands::schema::edit_schema()}}}),
    ]
}

pub(super) fn call(name: &str, args: &Value) -> Value {
    let Some(path) = args
        .get("path")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
    else {
        return tool_error("missing path");
    };
    let edit = name == NAMES[1];
    let request = &args["request"];
    let draft = args.get("draft").and_then(Value::as_str);
    // Only the stored operation identifies a calibration proposal. An accept request
    // carries no proposal fields and must never be able to opt itself out of review.
    if edit && request["mode"] == "accept" {
        let Some(id) = request["operation_id"].as_str() else {
            return tool_error("missing operation_id");
        };
        let root = Path::new(path);
        match voxlet_authoring::repository::Index::open(root)
            .and_then(|index| index.is_calibration_trial(root, id))
        {
            Ok(true) => {
                return tool_error(
                    "calibration proposals require human acceptance through the CLI",
                );
            }
            Err(error) => return tool_error(error),
            _ => {}
        }
    }
    let operation = request["op"].as_str().unwrap_or_default();
    let selection = match images::Selection::parse(args, operation, edit) {
        Ok(selection) => selection,
        Err(error) => return tool_error(error),
    };
    match dispatch(edit, Path::new(path), request.clone(), draft) {
        Ok(payload) => match selection {
            Some(selection) => selection
                .attach(Path::new(path), operation, payload)
                .unwrap_or_else(tool_error),
            None => tool_text_ok(payload),
        },
        Err(e) => tool_error(e),
    }
}

#[test]
fn calibration_proposals_share_the_cli_contract_but_require_human_acceptance() {
    use voxlet_compiler::media::storage::ScratchDir;
    let scratch = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let path = scratch.path().join("project");
    let mcp = |edit: bool, request: &Value| {
        let result = call(
            NAMES[usize::from(edit)],
            &json!({"path":path,"request":request}),
        );
        let text = result["content"][0]["text"].as_str().unwrap();
        if result["isError"] == true {
            Err(text.to_owned())
        } else {
            Ok(serde_json::from_str::<Value>(text).unwrap())
        }
    };
    let [query, edit] = definitions();
    let schema = &edit["inputSchema"]["properties"]["request"];
    assert_eq!(schema, &crate::commands::schema::edit_schema());
    assert_eq!(
        query["inputSchema"]["properties"]["request"],
        crate::commands::schema::query_schema()
    );
    assert_eq!(
        schema["properties"]["spec"]["properties"]["max_budget"]["maximum"],
        u16::MAX
    );
    let source = crate::commands::schema::authoring::source_example();
    let created = dispatch(true, &path, json!({"mode":"create","source":source}), None).unwrap();
    let base = &created["revision"];
    let view = |id: &str, role: &str, yaw: i32| {
        // The validation view must come from an independent reference.
        let image = if role == "fit" {
            "0123456789abcdef"
        } else {
            "fedcba9876543210"
        };
        json!({
            "view_id":id,"role":role,"yaw_deg":yaw,"time_ms":150,
            "camera":{"target":[0,0,0],"yaw_deg":yaw,"pitch_deg":0,"ortho_height":10,"size":[64,64]},
            "render":{"lighting":"studio","shading":"raw","outline":false,"detail":"full","lod_bias":1,"particle_budget":200},
            "reference":{"content_id":image,"natural_size":[64,64],"crop_rect":[0,0,64,64],"license_scope":"test"},
            "anchors":[{"id":"tip","role":"validation","image_px":[30,30],"canvas_px":[30,30]}]
        })
    };
    let saved = mcp(
        true,
        &json!({"mode":"save_calibration","operation_id":"save","base_revision":base,
        "project":{"entity_id":source["entity_id"],"entity_revision":base,"schema_version":1,
          "views":{"front":view("front","fit",0),"side":view("side","holdout",45)}}}),
    )
    .unwrap();
    let calibration = &saved["calibration_revision"];
    assert!(calibration.is_string());
    let history = || dispatch(false, &path, json!({"op":"history"}), None).unwrap();
    assert_eq!(history()["calibration_revision"], *calibration);
    let mut proposal = json!({"mode":"propose_calibration","operation_id":"fit","base_revision":base,
        "spec":{"base_revision":base,"calibration_revision":calibration,
            "allowed_reps":["front"],"allowed_parts":["bar"],"allowed_ops":["shift_layer"],
            "reason":"align tip","expected_improvement":"lower tip error","max_budget":1,
            "mutations":[{"rep":"front","ops":[{"op":"shift_layer","part":"bar","action":"swing","beat":1,"delta_px":[1,0]}]}]}});
    for (key, value) in [
        ("allowed_parts", json!(["other"])),
        ("allowed_reps", json!(["solid"])),
        ("allowed_ops", json!(["angle"])),
        ("base_revision", json!("old")),
        ("calibration_revision", json!("old")),
        ("max_budget", json!(0)),
        (
            "ai_audit",
            json!({"model":"test","input_revision":base,"calls":1,"retries":1,"duration_ms":5}),
        ),
    ] {
        let mut bad = proposal.clone();
        bad["spec"][key] = value;
        assert_eq!(
            mcp(true, &bad).unwrap_err(),
            dispatch(true, &path, bad, None).unwrap_err()
        );
    }
    for key in ["project", "review", "candidate_revision"] {
        let mut bad = proposal.clone();
        bad[key] = json!({});
        assert!(mcp(true, &bad).is_err());
    }
    assert_eq!(history()["operations"].as_object().unwrap().len(), 1);
    let draft = mcp(true, &proposal).unwrap();
    assert_eq!(draft["stop"], "insufficient_evidence");
    assert_eq!(draft["entry"]["eligible"], false);
    let candidate = &draft["entry"]["candidate_revision"];
    let replay = dispatch(true, &path, proposal.clone(), None).unwrap();
    assert_eq!(replay["entry"]["candidate_revision"], *candidate);
    assert_eq!(history()["active_revision"], *base);
    // Synthetic evidence exercises the review gate independently of GPU availability.
    let report = |revision: &Value, delta: u32| {
        let measured = |id: &str, role: &str| {
            json!({
                "view_id":id,"role":role,"contour_iou":0.9,"occlusion_checks":[],"unknown_items":[],
                "anchor_errors":[{"anchor_id":"tip","px_error":delta,"px_delta":[delta,0],"frame_ratio":delta as f32/64.,"visible":true}]
            })
        };
        json!({"entity_revision":revision,"calibration_revision":calibration,"rep":"front","action":"swing",
            "time_ms":150,"fitting_mode":false,"point_budget":200,
            "views":[measured("front","fit"),measured("side","holdout")]})
    };
    proposal["operation_id"] = json!("verify");
    proposal["base_deviation"] = report(base, 5);
    proposal["candidate_deviation"] = report(candidate, 1);
    let confirmed = dispatch(true, &path, proposal.clone(), None).unwrap();
    assert_eq!(confirmed["entry"]["eligible"], true);
    let audit = mcp(false, &json!({"op":"trial","operation_id":"verify"})).unwrap();
    assert_eq!(audit["calibration_audit"], confirmed["calibration_audit"]);
    let accept = json!({"mode":"accept","operation_id":"verify","base_revision":base,"candidate_revision":candidate});
    assert!(mcp(true, &accept).unwrap_err().contains("human acceptance"));
    assert_eq!(history()["active_revision"], *base);
    let accepted = dispatch(true, &path, accept, None).unwrap();
    assert_eq!(accepted["active_revision"], *candidate);
    proposal["operation_id"] = json!("stale");
    assert!(mcp(true, &proposal).unwrap_err().contains("stale"));
}

#[test]
fn fresh_process_reads_the_same_archived_motion_and_rejects_stale_edits() {
    use crate::commands::schema::lookup;
    use voxlet_compiler::media::storage::ScratchDir;
    let scratch = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let root = scratch.path().join("entity");
    let request = |tool, request| {
        super::handle_mcp_request(
            &mut super::McpSession::default(),
            &json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{
                "name":tool,"arguments":{"path":root,"request":request}
            }}),
        )
        .unwrap()["result"]
            .clone()
    };
    let example = |name| (lookup(name).unwrap().example)();
    let create = request(
        NAMES[1],
        json!({"mode":"create","source":crate::commands::schema::authoring::source_example()}),
    );
    assert_eq!(create["isError"], false, "{create}");
    let query = example("entity-query");
    let response = request(NAMES[0], query.clone());
    let actual: Value =
        serde_json::from_str(response["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(actual, dispatch(false, &root, query, None).unwrap());
    assert_eq!(actual["evidence"]["samples"].as_array().unwrap().len(), 3);
    let stale = request(NAMES[1], example("entity-edit"));
    assert_eq!(stale["isError"], true);
    assert!(
        dispatch(false, &root, json!({"op":"history"}), None).unwrap()["operations"]
            .as_object()
            .unwrap()
            .is_empty()
    );
}

#[test]
fn sprite_plan_uses_the_same_pixels_in_mcp_cli_and_memory() {
    use image::{Rgba, RgbaImage};
    use voxlet_authoring::portable::Request;
    use voxlet_compiler::media::storage::ScratchDir;
    let scratch = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let path = scratch.path().join("sheet.png");
    let mut image = RgbaImage::new(8, 4);
    image.put_pixel(1, 1, Rgba([13, 70, 224, 255]));
    image.put_pixel(6, 1, Rgba([13, 70, 224, 255]));
    image.save(&path).unwrap();
    let args = json!({"op":"sprite_plan","options":{"frame_ms":100,"seed":[1,1]}});
    let result = call(NAMES[0], &json!({"path":path,"request":args}));
    assert_eq!(result["isError"], false, "{result}");
    let plan: Value = serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(plan["grid"], json!([2, 1]));
    assert_eq!(plan["track"]["points"], json!([[1, 1], [2, 1]]));
    assert_eq!(plan, dispatch(false, &path, args.clone(), None).unwrap());
    assert!(dispatch(false, &path, args.clone(), Some("draft")).is_err());
    assert!(dispatch(
        false,
        &path,
        json!({"op":"sprite_plan","options":{"confirm":{}}}),
        None
    )
    .is_err());
    let mut inline = args;
    inline["size"] = json!([8, 4]);
    let hex: String = image.as_raw().iter().map(|b| format!("{b:02x}")).collect();
    inline["rgba_hex"] = json!(hex);
    let portable = serde_json::from_value::<Request>(inline)
        .unwrap()
        .run()
        .unwrap();
    assert_eq!(plan, portable.result);
    assert!(portable.files.is_empty());
    assert_eq!(std::fs::read_dir(scratch.path()).unwrap().count(), 1);
    let review = json!({"op":"regions","options":plan["region_options"]});
    let checked = dispatch(false, &path, review, None).unwrap();
    assert_eq!(checked["source_id"], plan["source_id"]);
    assert!(checked["candidate"].is_object());
}

#[test]
fn numbered_raster_map_and_portable_regions_share_the_same_source_and_confirmation() {
    use image::{Rgba, RgbaImage};
    use voxlet_authoring::portable::Request;
    use voxlet_compiler::media::storage::ScratchDir;
    let scratch = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let path = scratch.path().join("markers.png");
    let mut image = RgbaImage::new(8, 4);
    image.put_pixel(1, 1, Rgba([30, 44, 253, 255]));
    image.put_pixel(5, 1, Rgba([30, 44, 253, 255]));
    image.save(&path).unwrap();
    let query = json!({"op":"regions","options":{"grid":[2,1]},"map":{"frame":1}});
    let response = call(NAMES[0], &json!({"path":path,"request":query}));
    assert_eq!(response["isError"], false);
    assert_eq!(response["content"][1]["mimeType"], "image/png");
    let native: Value =
        serde_json::from_str(response["content"][0]["text"].as_str().unwrap()).unwrap();
    let hex: String = image.as_raw().iter().map(|b| format!("{b:02x}")).collect();
    let portable = |settings: Value| {
        serde_json::from_value::<Request>(json!({
            "op":"regions","size":[8,4],"rgba_hex":hex,"options":settings
        }))
        .unwrap()
        .run()
        .unwrap()
        .result
    };
    let observed = portable(query["options"].clone());
    assert_eq!(observed["source_id"], native["source_id"]);
    assert_eq!(observed["frames"], native["frames"]);
    let confirm = json!({"grid":[2,1],"confirm":{"source_id":native["source_id"],
        "entity_id":"sample","rep":"side","parts":[{"part":"led","role":"indicator","regions":[[1],[1]]}],
        "clip":{"action":"hold","edges_ms":[0,140,350]}
    }});
    let from_png = dispatch(
        false,
        &path,
        json!({"op":"regions","options":confirm}),
        None,
    )
    .unwrap();
    assert_eq!(from_png, portable(confirm));
    let project = scratch.path().join("sample");
    let policy = json!({"rules":{"light":{"kind":"visible","rep":"side","action":"__rest","part":"led","min_pixels":1}}});
    dispatch(
        true,
        &project,
        json!({"mode":"create","source":from_png["candidate"],"policy":policy}),
        None,
    )
    .unwrap();
    let checks = dispatch(false, &project, json!({"op":"checks"}), None).unwrap();
    assert_eq!(checks["evidence"]["checks"]["light"]["status"], "pass");
    let read = dispatch(
        false,
        &project,
        json!({"op":"source","rep":"side","part":"led"}),
        None,
    )
    .unwrap();
    assert_eq!(
        read["evidence"]["source"]["observed"]["hidden_pixels"],
        "unknown"
    );
}

#[test]
fn split_from_a_file_and_inline_pixels_have_identical_editable_revisions() {
    use image::{Rgba, RgbaImage};
    use voxlet_authoring::{portable::Request, repository::Index};
    use voxlet_compiler::{entity::Document, media::storage::ScratchDir};

    let scratch = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let path = scratch.path().join("input.png");
    let mut image = RgbaImage::from_pixel(8, 6, Rgba([12, 34, 56, 255]));
    image.put_pixel(2, 3, Rgba([244, 111, 0, 255]));
    image.save(&path).unwrap();
    let project = scratch.path().join("project");
    let request = json!({"mode":"split","entity_id":"sample","input":{"kind":"image","image":path,"seed":[2,3]}});
    let response = call(NAMES[1], &json!({"path":project,"request":request}));
    assert_eq!(response["isError"], false, "{response}");
    let result: Value =
        serde_json::from_str(response["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(result["visual_review"], true);
    assert!(result.get("candidate").is_none());
    let hex: String = image.as_raw().iter().map(|b| format!("{b:02x}")).collect();
    let inline =
        serde_json::from_value::<Request>(json!({"op":"split","entity_id":"sample","size":[8,6],
        "input":{"kind":"image","image":hex,"seed":[2,3]}}))
        .unwrap()
        .run()
        .unwrap()
        .result;
    let doc: Document = serde_json::from_value(inline["candidate"].clone()).unwrap();
    assert_eq!(inline["source_point_counts"], result["source_point_counts"]);
    assert_eq!(result["source_point_counts"]["target"]["ink"], 1);
    assert_eq!(doc.revision().unwrap(), result["revision"]);
    assert!(dispatch(true, &project, request, None).is_err());
    std::fs::remove_file(&path).unwrap();
    let from_disk = Index::open(&project)
        .unwrap()
        .current(&project)
        .unwrap()
        .source(&project)
        .unwrap();
    assert_eq!(from_disk.revision().unwrap(), result["revision"]);
    let read = dispatch(
        false,
        &project,
        json!({"op":"source","rep":"dots","part":"layer0","patch":"target_inferred","point_id":"p2_3"}),
        None,
    )
    .unwrap();
    assert_eq!(
        read["evidence"]["source"]["data"]["material"]["rgb"],
        json!([12, 34, 56])
    );
    // The persisted particles are sufficient to split and edit a second region.
    let trial = dispatch(
        true,
        &project,
        json!({"mode":"trial","operation_id":"second","base_revision":result["revision"],
            "changes":[{"rep":"dots","ops":[
                {"op":"split","part":"layer0","patch":"ink","seed":"p4_3","radius":0.5,"new_part":"piece"},
                {"op":"move_patch","part":"piece","patch":"ink","delta":[0,-1,0]}
            ]}]}),
        None,
    )
    .unwrap();
    assert_eq!(trial["active_revision"], result["revision"]);
    assert_eq!(trial["entry"]["eligible"], true);
    let draft = dispatch(false, &project, json!({"op":"describe"}), Some("second")).unwrap();
    let nodes = &draft["evidence"]["representations"]["dots"]["sources"];
    assert_eq!(nodes["piece"]["source_point_counts"]["ink"], 1);
    assert_eq!(nodes["layer0"]["source_point_counts"]["piece_inferred"], 1);
}

#[test]
fn split_rejects_unaligned_inputs_before_writing_a_project() {
    use image::RgbaImage;
    use voxlet_compiler::media::storage::ScratchDir;
    let scratch = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let path = scratch.path().join("input.png");
    let other = scratch.path().join("other.png");
    RgbaImage::new(8, 6).save(&path).unwrap();
    RgbaImage::new(6, 8).save(&other).unwrap();
    let root = scratch.path().join("project");
    for input in [
        json!({"kind":"mask","image":path,"mask":other}),
        json!({"kind":"layers","layers":[path,other]}),
    ] {
        let request = json!({"mode":"split","entity_id":"sample","input":input});
        assert!(dispatch(true, &root, request, None)
            .unwrap_err()
            .contains("identical dimensions"));
        assert!(!root.exists());
    }
}

#[test]
fn particle_map_and_joint_edits_reopen_at_the_confirmed_revision() {
    use voxlet_compiler::media::storage::ScratchDir;

    let scratch = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let path = scratch.path().join("unit");
    let created = dispatch(true, &path, json!({"mode":"create","source":{
        "schema_version":5,"entity_id":"unit","parts":{"arm":{"role":"arm"}},
        "representations":{"dots":{"kind":"surface","spacing":0.5,"nodes":{
            "arm":{"patches":{"ink":{"material":{"rgb":[8,40,80]},"shape":{"kind":"points","points":{
                "a":{"pos":[-1,0,0],"normal":[0,-1,0],"radius":0.6},
                "b":{"pos":[1,0,0],"normal":[0,-1,0],"radius":0.6}
            }}}}}
        }}}
    }}), None).unwrap();
    let base = &created["revision"];
    let request = json!({"op":"probe_region","rep":"dots","action":"__rest","time_ms":0,
        "size":[96,96],"view_deg":[0,0],"revision":base,"map":true,
        "region":{"kind":"rect","rect":[0,0,96,96]}});
    let response = call(NAMES[0], &json!({"path":path,"request":request}));
    assert_eq!(response["isError"], false, "{response}");
    assert_eq!(response["content"][1]["mimeType"], "image/png");
    let report: Value =
        serde_json::from_str(response["content"][0]["text"].as_str().unwrap()).unwrap();
    let group = &report["evidence"]["groups"][0];
    assert_eq!(group["selection"]["ranges"], json!([["a", "b"]]));
    let image = image::open(path.join(report["image"]["path"].as_str().unwrap()))
        .unwrap()
        .to_rgba8();
    let [y, x, _]: [u32; 3] = serde_json::from_value(group["runs"][0].clone()).unwrap();
    assert_eq!(json!(&image.get_pixel(x, y).0[..3]), group["map_rgb"]);
    let draft = dispatch(true, &path, json!({"mode":"trial","base_revision":base,"operation_id":"paint",
        "changes":[{"rep":"dots","ops":[
            {"op":"draw","part":"arm","patch":"ink","stroke":{"id":"paint",
                "region":{"kind":"selection","selection":group["selection"]},
                "effect":{"kind":"paint","material":{"rgb":[120,50,10]}}}},
            {"op":"set_joint","part":"arm","pivot_point":{"part":"arm","patch":"ink","point_id":"a"}}
        ]}]}), None).unwrap();
    assert_eq!(draft["active_revision"], *base);
    assert_eq!(draft["joint_impacts"]["arm"]["actions"], json!([]));
    let candidate = &draft["entry"]["candidate_revision"];
    dispatch(
        true,
        &path,
        json!({"mode":"accept","base_revision":base,"operation_id":"paint",
        "candidate_revision":candidate}),
        None,
    )
    .unwrap();
    let reopened = dispatch(
        false,
        &path,
        json!({"op":"source","rep":"dots","part":"arm",
        "patch":"ink","point_id":"b"}),
        None,
    )
    .unwrap();
    assert_eq!(reopened["revision"], *candidate);
    assert_eq!(
        reopened["evidence"]["source"]["data"]["material"]["rgb"],
        json!([120, 50, 10])
    );
    assert!(dispatch(false, &path, request, None)
        .unwrap_err()
        .contains("stale"));
}

#[test]
fn timed_trial_has_the_same_revision_through_cli_mcp_and_portable_session() {
    use voxlet_authoring::portable::{Session, SessionCommand};
    use voxlet_compiler::media::storage::ScratchDir;

    let scratch = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let project = scratch.path().join("timed");
    let source: Value = serde_json::from_str(include_str!(
        "../../../../../examples/authoring/inspector/entity.json"
    ))
    .unwrap();
    let mut policy: Value = serde_json::from_str(include_str!(
        "../../../../../examples/authoring/inspector/checks.json"
    ))
    .unwrap();
    // Compare numerical checks and revision storage. Image approval is
    // tested separately and cannot be granted by a portable session.
    policy["visual_review"] = json!(false);
    let created = dispatch(
        true,
        &project,
        json!({"mode":"create","source":source,"policy":policy}),
        None,
    )
    .unwrap();
    let base = &created["revision"];
    let changes = json!([{"rep":"solid","ops":[
        {"op":"insert_key","part":"forearm.r","action":"wave.r","key":{"ms":250,"deg":24}}
    ]}]);
    let trial =
        json!({"mode":"trial","operation_id":"insert250","base_revision":base,"changes":changes});
    let via_mcp = call(NAMES[1], &json!({"path":project,"request":trial}));
    assert_eq!(via_mcp["isError"], false, "{via_mcp}");
    let draft: Value =
        serde_json::from_str(via_mcp["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(draft["schema_version"], 5);
    assert_eq!(draft["candidate_schema_version"], 5);
    assert_eq!(draft["active_revision"], *base);
    let candidate = &draft["entry"]["candidate_revision"];
    let again = dispatch(true, &project, trial, None).unwrap();
    assert_eq!(again["entry"]["candidate_revision"], *candidate);

    let mut session = Session::default();
    let mut send = |request: Value| {
        let step: SessionCommand = serde_json::from_value(request).unwrap();
        session.execute(step).unwrap().result
    };
    send(json!({"op":"append","sequence":0,"text":source.to_string()}));
    let opened = send(json!({"op":"open","revision":base,"policy":policy}));
    assert_eq!(opened["capabilities"], created["capabilities"]);
    let preview = send(json!({"op":"trial","base_revision":base,"changes":changes}));
    assert_eq!(preview["candidate_revision"], *candidate);
    assert_eq!(preview["trial"]["eligible"], true);
    let confirmed = dispatch(
        true,
        &project,
        json!({"mode":"accept","operation_id":"insert250",
        "base_revision":base,"candidate_revision":candidate}),
        None,
    )
    .unwrap();
    assert_eq!(confirmed["active_revision"], *candidate);
    assert_eq!(confirmed["schema_version"], 5);
    let accepted = send(json!({"op":"accept","base_revision":base,"candidate_revision":candidate}));
    let reopened = dispatch(false, &project, json!({"op":"history"}), None).unwrap();
    assert_eq!(reopened["active_revision"], accepted["revision"]);
    let bad = json!({"mode":"trial","operation_id":"unknown","base_revision":candidate,
        "changes":[{"rep":"solid","ops":[{"op":"overwrite_keys","part":"forearm.r"}]}]});
    assert!(dispatch(true, &project, bad, None).is_err());
}

#[test]
fn drawing_share_and_editable_cast_use_the_same_reviewed_pixels() {
    use voxlet_compiler::media::storage::{self, ScratchDir};
    let tmp = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let root = tmp.path();
    let sheet = root.join("keys.png");
    storage::save_rgba8(
        &sheet,
        &image::RgbaImage::from_pixel(8, 4, image::Rgba([230, 50, 25, 255])),
    )
    .unwrap();
    let plan = dispatch(
        false,
        &sheet,
        json!({"op":"sprite_plan","options":{"grid":[2,1],"frame_ms":120}}),
        None,
    )
    .unwrap();
    let share = json!({"mode":"drawing","sheet":"keys.png","output":"postcard",
        "grid":plan["grid"],"source_id":plan["source_id"],
        "task":{"kind":"share","clips":[{"action":"wave","cells":[0,1],"edges_ms":[0,80,180]}]}});
    let response = call(NAMES[1], &json!({"path":root,"request":share}));
    assert_eq!(response["isError"], false, "{response}");
    assert!(root.join("postcard/index.html").is_file());
    let mut options = plan["region_options"].clone();
    options["confirm"]["clip"] = json!({"action":"wave","edges_ms":[0,80,180]});
    let reviewed = dispatch(
        false,
        &sheet,
        json!({"op":"regions","options":options}),
        None,
    )
    .unwrap();
    dispatch(
        true,
        &root.join("resident"),
        json!({"mode":"create","source":reviewed["candidate"]}),
        None,
    )
    .unwrap();
    dispatch(
        true,
        root,
        json!({"mode":"compose","output":"scene","cast":{"id":"home",
        "assets":{"resident":{"directory":"resident","rep":"pixels"}},
        "actors":{"a":{"asset":"resident","action":"wave"}},
        "sites":{"greeting":{"actor":"a","uses":["greet"],"marker":{"part":"drawing"}}}}}),
        None,
    )
    .unwrap();
    let now = call(
        NAMES[0],
        &json!({"path":root.join("scene"),"request":{"op":"world_sites","time_ms":80}}),
    );
    assert_eq!(now["isError"], false, "{now}");
    let result: Value = serde_json::from_str(now["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(result["time_ms"], 80);
    assert_eq!(result["sites"][0]["id"], "greeting");
    let event = json!({"time_ms":10,"seq":1,"kind":{"kind":"seek_clip","actor_id":"a","clip_id":"wave","time_ms":80}});
    let replay = |events| {
        dispatch(
            false,
            &root.join("scene"),
            json!({"op":"world_sites",
        "time_ms":10,"recording":{"scene_id":result["scene_id"],"events":events}}),
            None,
        )
    };
    assert_eq!(replay(json!([event])).unwrap()["replayed_inputs"], 1);
    assert!(replay(json!([event, event])).is_err());
}
