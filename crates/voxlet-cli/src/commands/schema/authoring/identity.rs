use serde_json::{json, Value};

fn id() -> Value {
    json!({"type":"string","minLength":1})
}

fn revision() -> Value {
    json!({"type":"string","pattern":"^[0-9a-f]{16}$"})
}

fn generation(description: &str) -> Value {
    json!({"type":"integer","minimum":1,"description":description})
}

fn cell() -> Value {
    json!({"type":"array","minItems":2,"maxItems":2,"items":{"type":"integer","minimum":0,"maximum":65535},
        "description":"[x,y] in the original layer drawing, before pose and compositing."})
}

fn rgb() -> Value {
    json!({"type":"array","minItems":3,"maxItems":3,"items":{"type":"integer","minimum":0,"maximum":255}})
}

fn named_target() -> Value {
    json!({
        "type":"object","required":["name","group"],"additionalProperties":false,
        "description":"Exact saved binding slot name and confirmed group ID from identity_catalog.",
        "properties":{"name":id(),"group":id()}
    })
}

fn action_destination() -> Value {
    json!({
        "type":"object","required":["name","action","beat"],"additionalProperties":false,
        "description":"Destination binding slot name, action ID and 0-based beat index matched from the seed target without caller cells. Slot names must be unused and not pending; duplicate names or duplicate effective beats (including loop seams) are rejected.",
        "properties":{
            "name":id(),
            "action":id(),
            "beat":{"type":"integer","minimum":0}
        }
    })
}

fn action_match() -> Value {
    let mut identity_id = revision();
    identity_id["description"] = json!(
        "Active accepted bindings identity_id from identity_catalog. Re-read after accepted edits, save_identity, identity_partition, identity_link or restores."
    );
    json!({
        "type":"object","required":["identity_id","target","destinations"],"additionalProperties":false,
        "description":"Cross-action identity match spec from one confirmed identity_catalog seed target to new action/beat destinations without caller cells. Same action with different effective beats is allowed; malformed pins, invalid/pending/occupied names, empty or duplicate destinations, duplicate effective beats including loop seams, or unknown actions/beats are rejected.",
        "properties":{
            "identity_id":identity_id,
            "target":named_target(),
            "destinations":{
                "type":"array","minItems":1,"uniqueItems":true,"items":action_destination(),
                "description":"Nonempty list of distinct destination {name,action,beat} targets with no caller cells."
            }
        }
    })
}

fn match_id() -> Value {
    let mut pin = revision();
    pin["description"] = json!(
        "Exact 16-hex match_id pin returned by a ready identity_match report for the same accepted revision, generation and matching object."
    );
    pin
}

fn identity_match_example() -> Value {
    json!({
        "op":"identity_match",
        "revision":"0123456789abcdef",
        "matching":{
            "identity_id":"fedcba9876543210",
            "target":{"name":"seed","group":"g"},
            "destinations":[{"name":"walk0","action":"walk","beat":0}]
        }
    })
}

fn identity_link_example() -> Value {
    json!({
        "mode":"identity_link",
        "operation_id":"link_walk",
        "base_revision":"0123456789abcdef",
        "base_generation":1,
        "matching":{
            "identity_id":"fedcba9876543210",
            "target":{"name":"seed","group":"g"},
            "destinations":[{"name":"walk0","action":"walk","beat":0}]
        },
        "match_id":"1122334455667788"
    })
}

fn positive_number(description: &str) -> Value {
    json!({"type":"number","exclusiveMinimum":0,"description":description})
}

fn named_edit() -> Value {
    let i32_int = json!({"type":"integer","minimum":i32::MIN,"maximum":i32::MAX});
    let delta_2d = json!({"type":"array","minItems":2,"maxItems":2,"items":i32_int});
    let delta_3d = json!({"type":"array","minItems":3,"maxItems":3,"items":{"type":"number"}});
    let at_least_one = json!([{"required":["drawing"]},{"required":["surface"]}]);
    let drawing = json!({
        "type":"object","required":["delta"],"additionalProperties":false,
        "description":"2D canvas deformation (x right, y down) for static __rest beat 0.",
        "properties":{
            "delta":delta_2d,
            "shear_x":{"type":"integer","minimum":i32::MIN,"maximum":i32::MAX,"default":0,
                "description":"Extra x pixel shift linearly from 0 at selected top to shear_x at bottom (nearest integer, ties away from zero). Only nonzero shear_x is rejected on zero-height selections."}
        }
    });
    let surface = json!({
        "type":"object","required":["delta"],"additionalProperties":false,
        "description":"3D patch-local XYZ deformation for static __rest beat 0 on named particles in one patch (top=max z, bottom=min z).",
        "properties":{
            "delta":delta_3d,
            "shear_x":{"type":"number","default":0,
                "description":"Extra x displacement linearly from 0 at selected top (max z) to shear_x at bottom (min z), transforming normals and equal-area disc radii as needed. Only nonzero shear_x is rejected on zero-height selections."}
        }
    });
    let flow_drawing = json!({
        "type":"object","required":["delta","radius"],"additionalProperties":false,
        "description":"2D continuous local flow warp (x right, y down, in canvas pixels) within the existing opaque silhouette on a nearest live layer for static __rest beat 0. Core translates by integer delta (canvas pixels); surrounding unbound ink follows smooth cubic falloff over 4-connected graph distance < radius canvas pixels without crossing transparent gaps or growing the canvas. Other confirmed cells across all slots on the same source stay pinned, and confirmed pixels cannot be lost.",
        "properties":{
            "delta":delta_2d,
            "radius":{"type":"integer","minimum":1,"maximum":u16::MAX,
                "description":"Positive integer 4-connected graph distance falloff radius in canvas pixels (strictly < radius px)."}
        }
    });
    let flow_surface = json!({
        "type":"object","required":["delta","radius","spacing"],"additionalProperties":false,
        "description":"3D patch-local XYZ flow deformation (in patch units) for static __rest beat 0 on named particles in one patch. Core translates by delta (patch units); unbound neighbors follow smooth cubic falloff along visible supported source links within radius (patch units) while other confirmed groups across slots stay pinned and disconnected sheets are protected. Positive spacing (patch units) triggers one boundary refinement pass on stretched pre-existing edges longer than spacing when effective materials match and both endpoints are unprotected (no promised upper bound on final edge length); refined children inherit a confirmed group only when both parents share it.",
        "properties":{
            "delta":delta_3d,
            "radius":positive_number("Positive falloff radius along visible supported source links, in patch units."),
            "spacing":positive_number("Positive stretched-edge refinement threshold in patch units triggering one boundary pass (no promised upper bound on final edge length).")
        }
    });
    let adapt_delta_3d = json!({
        "type":"array","minItems":3,"maxItems":3,"items":{"type":"number"},"default":[0,0,0],
        "description":"Optional 3D patch-local XYZ translation in patch units applied first via local flow transport before topology passes (default [0,0,0])."
    });
    let adapt_surface = json!({
        "type":"object","required":["radius","spacing"],"additionalProperties":false,
        "description":"3D patch-local XYZ topology adaptation (in patch units) for static __rest beat 0 on confirmed named points in one patch. Scopes the rest support graph by radius (patch units) with all other confirmed addresses on the patch pinned. Applies optional delta (patch units) first via local flow transport, then runs deterministic bounded topology passes (1..=6) merging redundant non-articulation points closer than 0.55*spacing (same ownership and material), splitting supported same-material edges longer than 1.5*spacing with >=0.75*spacing clearance, and optionally repairing gap centers using opposed parents and two enclosing shared-neighbor witnesses without bridging disconnected sheets or erased, pinned, or mixed-material regions (no promise of globally uniform spacing).",
        "properties":{
            "radius":positive_number("Positive rest support graph scope radius, in patch units."),
            "spacing":positive_number("Positive target spacing scale in patch units used for merge (<0.55*spacing) and split (>1.5*spacing with >=0.75*spacing clearance) thresholds (no promise of globally uniform spacing)."),
            "passes":{"type":"integer","minimum":1,"maximum":6,"default":6,
                "description":"Optional deterministic topology pass limit in 1..=6 with early exit (default 6)."},
            "repair_gaps":{"type":"boolean","default":false,
                "description":"Optional flag enabling gap-center repair with opposed parents and two enclosing shared-neighbor witnesses (default false)."},
            "delta":adapt_delta_3d
        }
    });
    let members = json!({
        "type":"array","minItems":1,"uniqueItems":true,"items":named_target(),
        "description":"Nonempty list of distinct confirmed additional identity_catalog targets (excluding the outer primary target)."
    });
    let mut coordinate_surface = flow_surface.clone();
    coordinate_surface["description"] = json!(
        "3D patch-local XYZ coordinated flow deformation (in patch units) for static __rest beat 0 on the union of primary and additional members in one patch. Core union translates by delta (patch units); unbound neighbors follow one shared smooth cubic falloff along visible supported source links within radius (patch units) while unselected confirmed groups across slots stay pinned and disconnected sheets are protected. Positive spacing (patch units) triggers the same boundary refinement pass as flow. Every visible original surface link touching a moved point must remain supported after deformation with relative length change abs(new/old-1) <= max_strain, or the edit is rejected atomically."
    );
    coordinate_surface["properties"]["max_strain"] = json!({
        "type":"number","minimum":0,"maximum":1,"default":0.5,
        "description":"Optional maximum allowed relative length change abs(new/old-1) on every visible original surface link touching a moved point, in 0..=1 (default 0.5)."
    });
    json!({"oneOf":[
        {
            "type":"object","required":["kind","rgb"],"additionalProperties":false,
            "description":"Exact 2D+3D paint edit. Paints the group's pixels on its bound action and beat and updates its shared 3D surface material across poses.",
            "properties":{"kind":{"const":"paint"},"rgb":rgb()}
        },
        {
            "type":"object","required":["kind"],"additionalProperties":false,
            "anyOf":at_least_one,
            "description":"Exact 2D/3D deform edit for static __rest beat 0. At least one of drawing or surface is required, and each supplied side must move at least one position. Summary changed_cells counts source pixels moving on canvas, and changed_particles counts changed particle records including orientation or radius updates at a stationary pivot.",
            "properties":{"kind":{"const":"deform"},"drawing":drawing,"surface":surface}
        },
        {
            "type":"object","required":["kind"],"additionalProperties":false,
            "anyOf":at_least_one,
            "description":"Opt-in 2D/3D local flow warp for static __rest beat 0. At least one of drawing or surface is required (no guessed 2D/3D correspondence), null and unknown fields are forbidden, and each supplied side must move at least one selected address. Rejects stale, unconfirmed, alias, locked, no-op, fold, degenerate, overstretch or collision edits; also_affected is empty. Summary changed_cells counts 2D destination cells that sample another original address (even if same RGBA), and changed_particles counts moved original 3D records including unbound followers and excluding births. identity_summary.flow adds drawing (followers: changed_cells subset with unbound source; resampled_cells: duplicate source-address uses beyond first; target_cells_after: output cells from core including copies) and surface (followers: moved original unbound neighbors excluding births; added_points: new child count; skipped_material_edges: qualifying stretched edges skipped due to effective material mismatch).",
            "properties":{"kind":{"const":"flow"},"drawing":flow_drawing,"surface":flow_surface}
        },
        {
            "type":"object","required":["kind","surface"],"additionalProperties":false,
            "description":"Opt-in 3D surface topology adaptation (with optional 2D local flow drawing warp) for static __rest beat 0. Requires surface (confirmed named points on one patch only; drawing is optional and never inferred), forbids null and unknown fields, and rejects stale, unconfirmed, alias, locked, or no-op surface edits; also_affected is empty. Summary changed_particles counts moved points plus removals not already moved, excluding births (surface_scope remains shared when only births occur); known source links keep IDs and explicit collapses record the kept endpoint mapping. identity_summary.adapt adds surface (passes, moved_points, followers, split_points, merged_points, repaired_gaps, points_before, points_after, stable: true only when an empty topology pass is observed) and optional drawing (same fields as identity_summary.flow.drawing).",
            "properties":{"kind":{"const":"adapt"},"surface":adapt_surface,"drawing":flow_drawing}
        },
        {
            "type":"object","required":["kind","members"],"additionalProperties":false,
            "anyOf":at_least_one,
            "description":"Opt-in coordinated 2D/3D local flow warp for static __rest beat 0 across the outer primary target plus nonempty distinct confirmed additional members on the same part and pixel/surface reps (disjoint addresses, no alias in requested domains, one named patch for surface). At least one of drawing or surface is required, null and unknown fields are forbidden, and one shared translation and follower solve is applied on the union without merging identities while preserving unselected pins including other tables. Rejects stale, unconfirmed, alias, locked, no-op, fold, degenerate, overstretch, collision, or link-strain violations atomically. Summary changed_cells and changed_particles count actual changes across all requested regions, and also_affected contains the explicitly added targets only. identity_summary.coordinate adds members (additional only), optional drawing (same fields as identity_summary.flow.drawing), and optional surface (same fields as identity_summary.flow.surface plus checked_links and max_observed_strain).",
            "properties":{"kind":{"const":"coordinate"},"members":members,"drawing":flow_drawing,"surface":coordinate_surface}
        },
        {
            "type":"object","required":["kind","members","rgb"],"additionalProperties":false,
            "description":"Cross-action 2D+3D named paint edit across the outer primary target plus nonempty distinct confirmed additional members on the same part and pixel/surface reps with distinct effective drawing beats. Requires the exact same nonempty set of physical particle addresses across all targets, rejects aliasing any nonparticipant or duplicated effective beat, null and unknown fields, or no-op edits, and applies rgb once per drawing and once to the shared surface while preserving alpha, source bindings, revision, locks, and pending/accept/history protections. Summary changed_cells and changed_particles count actual changes across all requested regions, and also_affected contains the explicitly added targets only. identity_summary.relay adds members (additional only) and drawings_changed.",
            "properties":{"kind":{"const":"relay"},"members":members,"rgb":rgb()}
        }
    ]})
}

fn world_identity_edit() -> Value {
    let mut actor = id();
    actor["description"] =
        json!("Scene actor ID whose pinned project alias and representation are edited.");
    let mut identity_id = revision();
    identity_id["description"] = json!(
        "Active accepted source bindings identity_id from identity_catalog for the selected actor's pinned project."
    );
    json!({
        "type":"object",
        "required":["actor","scope","base_generation","identity_id","target","edit"],
        "additionalProperties":false,
        "description":"Opt-in scene instance identity edit. Actor scope edits only this actor (cloning a shared alias to a deterministic unused alias); asset scope edits all actors sharing that alias explicitly, not duplicate mappings to the same directory.",
        "properties":{
            "actor":actor,
            "scope":{
                "enum":["actor","asset"],
                "description":"actor changes only this actor (forking a shared alias under a deterministic unused alias); asset changes all actors sharing that alias explicitly."
            },
            "base_generation":generation("Active 1-based history.generation of the selected actor's pinned source project."),
            "identity_id":identity_id,
            "target":named_target(),
            "edit":named_edit()
        }
    })
}

fn import_region() -> Value {
    let id = id();
    json!({
        "type":"object","required":["part","group"],"additionalProperties":false,
        "description":"Named candidate group region on one drawable part in top-left sampled canvas coordinates.",
        "properties":{
            "part":id,
            "group":id,
            "rect":{
                "type":"array","minItems":4,"maxItems":4,
                "items":{"type":"integer","minimum":0,"maximum":u32::MAX},
                "description":"Optional half-open [x,y,width,height] in top-left sampled canvas coordinates with positive width and height. Omit to select all visible ink in the part."
            }
        }
    })
}

fn particle() -> Value {
    let id = id();
    json!({"oneOf":[
        {"type":"object","required":["kind","patch","point_id"],"additionalProperties":false,
            "properties":{"kind":{"const":"point"},"patch":id,"point_id":id}},
        {"type":"object","required":["kind","patch","section","uv"],"additionalProperties":false,
            "properties":{"kind":{"const":"sample"},"patch":id,"section":{"type":"integer","minimum":0,"maximum":u32::MAX},
                "uv":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"number","minimum":0,"maximum":1}}}}
    ]})
}

fn group() -> Value {
    json!({
        "type":"object","required":["id","cells","particles"],"additionalProperties":false,
        "properties":{
            "id":id(),
            "cells":{"type":"array","minItems":1,"uniqueItems":true,"items":cell()},
            "particles":{"type":"array","minItems":1,"uniqueItems":true,"items":particle()}
        }
    })
}

fn table(groups_only: bool) -> Value {
    let id = id();
    let groups = json!({"type":"object","required":["kind","groups"],"additionalProperties":false,
        "description":"Confirmed groups with disjoint cell and particle addresses.",
        "properties":{"kind":{"const":"groups"},"groups":{"type":"array","minItems":1,"items":group()}}});
    let links = if groups_only {
        groups
    } else {
        json!({"oneOf":[
            {"type":"object","required":["kind","patch"],"additionalProperties":false,
                "description":"Opt in only for aligned source cells and point names pX_Y.",
                "properties":{"kind":{"const":"grid"},"patch":id}},
            groups
        ]})
    };
    json!({
        "type":"object","required":["entity_id","revision","part","pixels","surface","action","beat","links"],
        "additionalProperties":false,"properties":{
            "entity_id":id,"revision":revision(),"part":id,
            "pixels":id,"surface":id,"action":id,"beat":{"type":"integer","minimum":0},"links":links
        }
    })
}

pub(super) fn extend_query(schema: &mut Value) {
    let id = id();
    let particle = particle();
    let legacy_target = schema["properties"]["target"].clone();
    let target = named_target();
    schema["properties"]["op"]["enum"]
        .as_array_mut()
        .unwrap()
        .extend([
            json!("identity"),
            json!("identity_migration"),
            json!("identity_draft"),
            json!("identity_bindings"),
            json!("identity_catalog"),
            json!("identity_match"),
        ]);
    schema["properties"]["target"] = json!({"oneOf":[legacy_target, target]});
    schema["properties"]["matching"] = action_match();
    schema["properties"]["table"] = table(false);
    schema["properties"]["from"] = json!({"oneOf":[
        {"type":"object","required":["kind","cell"],"additionalProperties":false,
            "properties":{"kind":{"const":"pixel"},"cell":cell()}},
        {"type":"object","required":["kind","particle"],"additionalProperties":false,
            "properties":{"kind":{"const":"surface"},"particle":particle}},
        {"type":"object","required":["kind","id"],"additionalProperties":false,
            "properties":{"kind":{"const":"group"},"id":id}}
    ]});
    schema["properties"]["rgb"] = rgb();
    schema["properties"]["generation"] =
        generation("1-based history.generation to read. Omit for the active generation.");
    schema["allOf"].as_array_mut().unwrap().extend([
        json!({
            "if":{"properties":{"op":{"const":"identity"}}},
            "then":{"required":["table","from"],"additionalProperties":false,
                "description":"Resolve a revision-bound pixel and particle group. Optional rgb proposes shared source color. Submit evidence.identity.proposal.changes with base_revision to trial. Keep next_table only after accepting the exact candidate.",
                "properties":{"op":{},"table":{},"from":{},"rgb":{}}}
        }),
        json!({
            "if":{"properties":{"op":{"const":"identity_bindings"}}},
            "then":{"additionalProperties":false,
                "description":"Read saved named binding tables for the active or specified 1-based history.generation without a draft. Invalidated slots appear under bindings.pending with a reason until re-verified with save_identity.",
                "properties":{"op":{},"generation":{}}},
            "else":{"not":{"required":["generation"]}}
        }),
        json!({
            "if":{"properties":{"op":{"const":"identity_catalog"}}},
            "then":{"additionalProperties":false,
                "description":"Discover accepted binding slots and confirmed groups on active accepted history, rejecting --draft. Omit target to list groups and pending slots without coordinates or tables. Pass exact target {name,group} to inspect source appearance and partition metadata (tile-local cell_bounds, drawing_aliases and surface_aliases) before identity_trial. Re-read pins after accepted edits, save_identity, identity_partition or restores. Re-verify pending slots with save_identity.",
                "properties":{"op":{},"target":target}},
            "else":{"properties":{"target":legacy_target}}
        }),
        json!({
            "if":{"properties":{"op":{"const":"identity_match"}}},
            "then":{"required":["revision","matching"],"additionalProperties":false,
                "description":"Read-only cross-action identity matcher on active accepted history (rejects --draft; check capabilities.identity_action_match). Matches one confirmed identity_catalog seed target to new destination {name,action,beat} slots without caller cells. Report returns entity_id, revision, generation, identity_id, target, ready, match_id, matches (each with method shared_frame|shared_tile|unique_patch and offset [dx,dy], or reason ambiguous|no_match|hidden|conflict|insufficient_context), and members ([{name,group}] excluding seed, including confirmed compatible exact aliases and new targets iff ready, otherwise []). Hidden drawings, ambiguity, no evidence, or partial aliases produce ready=false or an error and never write. Only when ready is true, commit atomically via identity_link with the same matching object, match_id, base_revision and base_generation, then re-read identity_catalog pins and pass members into identity_trial relay.",
                "properties":{"op":{},"revision":revision(),"matching":{}},
                "examples":[identity_match_example()]},
            "else":{"not":{"required":["matching"]}}
        }),
    ]);
    extend_migration(schema, particle);
}

fn extend_migration(schema: &mut Value, particle: Value) {
    let name = id();
    let revision = revision();
    let table = &schema["properties"]["table"];
    let scope = json!({"oneOf":[
        {"type":"object","additionalProperties":false,"required":["kind","table"],
            "properties":{"kind":{"const":"bindings"},"table":table}},
        {"type":"object","additionalProperties":false,"required":["kind","entity_id","revision","surface","part","patch"],
            "properties":{"kind":{"const":"surface"},"entity_id":name,"revision":revision,
                "surface":name,"part":name,"patch":name,"track":{"type":"array","items":particle}}}
    ]});
    schema["properties"]["scope"] = scope;
    schema["properties"]["base_revision"] = revision.clone();
    schema["properties"]["candidate_revision"] = revision.clone();
    schema["allOf"].as_array_mut().unwrap().push(json!({
        "if":{"properties":{"op":{"const":"identity_draft"}}},
        "then":{"required":["scope","base_revision","candidate_revision"],"additionalProperties":false,
            "description":"With a pending entity draft, replay its stored edits for a read-only identity report. Pass the operation ID as draft outside the request. When capabilities.identity_form_nearest is true, only an actual shape_trial draft (never an ordinary trial edit or stateless identity_migration) can prove static __rest beat 0 nearest-neighbor form correspondence for explicit groups tables (not grid; legacy drawing nearest is unchanged). When capabilities.identity_form_coverage is true, an actual shape_trial form target kind coverage uses the same fields as drawing with Linear sampling (not grid), requiring actual contributors to share one group or reporting drawing_mixed_ownership. Always inspect issues and adopt next_table only after accepting the exact candidate.",
            "properties":{"op":{},"scope":{},"base_revision":{},"candidate_revision":{}}}
    }));
    schema["properties"]["transition"] = json!({"oneOf":[
        {"type":"object","additionalProperties":false,"required":["kind","changes"],
            "properties":{"kind":{"const":"edits"},"candidate_revision":revision,
                "changes":{"type":"array","minItems":1,"description":"Exact ordered changes from one entity trial, including edits to other representations.",
                    "items":{"type":"object","additionalProperties":false,"required":["rep","ops"],
                        "properties":{"rep":name,"ops":{"type":"array","minItems":1,
                            "items":{"type":"object","required":["op","part"],"description":"One entity-edit operation."}}}}}}},
        {"type":"object","additionalProperties":false,"required":["kind","candidate"],
            "properties":{"kind":{"const":"reimport"},"candidate":{"type":"object",
                "required":["schema_version","entity_id","parts","representations","model_provenance"],
                "description":"Complete editable document imported from the same model. Preserve its original provenance."}}}
    ]});
    schema["allOf"].as_array_mut().unwrap().push(json!({
        "if":{"properties":{"op":{"const":"identity_migration"}}},
        "then":{"required":["scope","transition"],"additionalProperties":false,
            "description":"Read-only continuity report for a complete trial or model reimport. Check issues. Adopt next_table only with the exact accepted candidate. Never substitute a nearby sample.",
            "properties":{"op":{},"scope":{},"transition":{}}}
    }));
}

pub(super) fn extend_edit_modes(schema: &mut Value) {
    schema["properties"]["mode"]["enum"]
        .as_array_mut()
        .unwrap()
        .extend([
            json!("save_identity"),
            json!("restore_history"),
            json!("identity_trial"),
            json!("identity_import"),
            json!("identity_partition"),
            json!("identity_link"),
        ]);
    let props = &mut schema["properties"];
    props["base_generation"] = generation(
        "Current 1-based history.generation or active_generation. Checked on new writes while preserving idempotent retries.",
    );
    props["generation"] = generation("Target 1-based history.generation to restore.");
    props["name"] = json!({
        "type":"string","minLength":1,
        "description":"Named binding slot to save or update. Saving clears that slot's pending status and keeps other slots."
    });
    props["table"] = table(true);
    let mut identity_id = revision();
    identity_id["description"] = json!(
        "Active accepted bindings identity_id from identity_catalog. Re-read after accepted edits, save_identity, identity_partition or restores."
    );
    props["identity_id"] = identity_id;
    props["target"] = named_target();
    props["edit"] = named_edit();
    props["groups"] = json!({
        "type":"array","minItems":2,"items":group(),
        "description":"At least two explicit replacement groups forming an exact disjoint cover of the target group's cells and separately its particles."
    });
    props["regions"] = json!({
        "type":"array","minItems":1,"items":import_region(),
        "description":"Nonempty region specs for identity_import. Group IDs must be unique per part and selected ink samples within a part must not overlap."
    });
    props["matching"] = action_match();
    props["match_id"] = match_id();
    props["identity_edit"] = world_identity_edit();
    schema["allOf"].as_array_mut().unwrap().extend([
        json!({
            "if":{"required":["base_generation"]},
            "then":{"properties":{"mode":{"enum":["save_identity","restore_history","identity_trial","identity_partition","identity_link"]}}}
        }),
        json!({
            "if":{"anyOf":[{"required":["identity_id"]},{"required":["target"]}]},
            "then":{"properties":{"mode":{"enum":["identity_trial","identity_partition"]}}}
        }),
        json!({
            "if":{"properties":{"mode":{"const":"save_identity"}}},
            "then":{"required":["operation_id","base_revision","base_generation","name","table"],"additionalProperties":false,
                "description":"Save one verified named explicit-groups binding table on the active 1-based history.generation (grid links are not persisted). Accepted edits advance unambiguous tables, and ambiguous or lost slots move to bindings.pending with a reason until re-verified and saved.",
                "properties":{"mode":{},"operation_id":{},"base_revision":{},"base_generation":{},"name":{},"table":{}}},
            "else":{"not":{"anyOf":[{"required":["name"]},{"required":["table"]}]}}
        }),
        json!({
            "if":{"properties":{"mode":{"const":"restore_history"}}},
            "then":{"required":["operation_id","base_revision","base_generation","generation","revision"],"additionalProperties":false,
                "description":"Restore one exact 1-based history.generation and matching revision with that entry's saved identity bindings as a new history entry. Legacy restore with revision alone picks the latest match.",
                "properties":{"mode":{},"operation_id":{},"base_revision":{},"base_generation":{},"generation":{},"revision":{}}},
            "else":{"not":{"required":["generation"]}}
        }),
        json!({
            "if":{"properties":{"mode":{"const":"identity_trial"}}},
            "then":{"required":["operation_id","base_revision","base_generation","identity_id","target","edit"],"additionalProperties":false,
                "description":"Stage a guarded 2D+3D paint/relay or static __rest beat 0 deform/flow/adapt/coordinate trial on confirmed identity_catalog target(s) pinned by base_revision, base_generation and identity_id. Shared 3D surface material updates apply across poses and may affect other groups, and loop endpoints edit together. Check identity_summary and render the draft before explicit accept or discard. Re-read catalog pins after accepted edits or restores, and re-verify pending slots with save_identity first.",
                "properties":{"mode":{},"operation_id":{},"base_revision":{},"base_generation":{},"identity_id":{},"target":{},"edit":{},"add_goals":{}}},
            "else":{"not":{"required":["edit"]}}
        }),
        json!({
            "if":{"properties":{"mode":{"const":"identity_partition"}}},
            "then":{"required":["operation_id","base_revision","base_generation","identity_id","target","groups"],"additionalProperties":false,
                "description":"Replace one confirmed identity_catalog target {name,group} with at least two explicit groups forming an exact disjoint cover of its cells and particles. Other groups stay untouched; uses the same history and idempotency rules as save_identity.",
                "properties":{"mode":{},"operation_id":{},"base_revision":{},"base_generation":{},"identity_id":{},"target":{},"groups":{}}},
            "else":{"not":{"required":["groups"]}}
        }),
        json!({
            "if":{"properties":{"mode":{"const":"identity_link"}}},
            "then":{"required":["operation_id","base_revision","base_generation","matching","match_id"],"additionalProperties":false,
                "description":"Commit a ready identity_match report atomically in one new 1-based history.generation without creating a draft or overwriting existing or pending slots (check capabilities.identity_action_match). Recomputes an identical ready match against base_revision, base_generation and match_id, writes metadata-only bindings with the same outputs and idempotency rules as identity_partition, and never writes when hidden, ambiguous, conflicting, lacking evidence, or only partially aliased. After linking, re-read identity_catalog pins and pass report.members into identity_trial relay.",
                "properties":{"mode":{},"operation_id":{},"base_revision":{},"base_generation":{},"matching":{},"match_id":{}},
                "examples":[identity_link_example()]},
            "else":{"not":{"anyOf":[{"required":["matching"]},{"required":["match_id"]}]}}
        }),
        json!({
            "if":{"properties":{"mode":{"const":"identity_import"}}},
            "then":{"required":["entity_id","input","regions"],"additionalProperties":false,
                "description":"Create a new project from aligned local RGBA source planes (dots surface and aligned live front) and return unconfirmed static __rest beat 0 identity table suggestions for regions. No auto-confirmation or persistence until separate save_identity. Supports image, mask, layers and non-tiled segments inputs; segments tile_size and empty or inferred-only parts are unsupported.",
                "properties":{
                    "mode":{},
                    "entity_id":{},
                    "input":{"properties":{"parts":{"items":{"not":{"required":["tile_size"]}}}}},
                    "regions":{},
                    "policy":{},
                    "license":{},
                    "max_vxc_bytes":{}
                }},
            "else":{"not":{"required":["regions"]}}
        }),
        json!({
            "if":{"properties":{"mode":{"const":"world_identity_trial"}}},
            "then":{"required":["scene","base_revision","operation_id","identity_edit"],"additionalProperties":false,
                "description":"Stage a guarded scene instance identity trial on the selected actor's pinned project using identity_edit without caller addresses or geometry. Scope actor edits only that actor (cloning a shared alias to a deterministic unused alias); scope asset edits all actors sharing that alias explicitly. Complete any required reviews and replay with world_accept, world_discard or world_restore.",
                "properties":{"mode":{},"scene":{},"base_revision":{},"operation_id":{},"identity_edit":{}}},
            "else":{"not":{"required":["identity_edit"]}}
        }),
    ]);
}

pub(super) fn extend_edits(schema: &mut Value) {
    schema["properties"]["op"]["enum"]
        .as_array_mut()
        .unwrap()
        .push(json!("paint_cells"));
    schema["allOf"].as_array_mut().unwrap().push(json!({
        "if":{"properties":{"op":{"const":"paint_cells"}}},
        "then":{"required":["action","beat","cells","rgb"],"additionalProperties":false,
            "description":"Paint nontransparent source cells on one palette or live drawing, retaining individual alpha. Use __rest at beat zero for the static source.",
            "properties":{"op":{},"part":{},"action":{},"beat":{},"rgb":rgb(),
                "cells":{"type":"array","minItems":1,"uniqueItems":true,"items":cell()}}}
    }));
}

#[test]
fn identity_persistence_schemas_are_strict_and_preserve_legacy_queries() {
    let has_required = |rule: &Value, expected: &[&str]| {
        let required = rule["then"]["required"].as_array().unwrap();
        assert_eq!(required.len(), expected.len());
        for field in expected {
            assert!(required.contains(&json!(field)));
        }
    };

    let query = super::query_schema();
    assert!(query["properties"]["op"]["enum"]
        .as_array()
        .unwrap()
        .contains(&json!("identity_bindings")));
    assert_eq!(query["properties"]["generation"]["minimum"], 1);
    assert!(query["properties"]["table"]["properties"]["links"]["oneOf"].is_array());
    let read_rule = query["allOf"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["if"]["properties"]["op"]["const"] == "identity_bindings")
        .unwrap();
    assert_eq!(read_rule["then"]["additionalProperties"], false);
    assert_eq!(
        read_rule["then"]["properties"],
        json!({"op":{},"generation":{}})
    );

    let edit = super::edit_schema();
    let modes = edit["properties"]["mode"]["enum"].as_array().unwrap();
    assert!(modes.contains(&json!("save_identity")));
    assert!(modes.contains(&json!("restore_history")));
    assert_eq!(edit["properties"]["generation"]["minimum"], 1);
    assert_eq!(edit["properties"]["base_generation"]["minimum"], 1);
    assert_eq!(
        edit["properties"]["table"]["properties"]["links"]["properties"]["kind"]["const"],
        "groups"
    );
    let save_rule = edit["allOf"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["if"]["properties"]["mode"]["const"] == "save_identity")
        .unwrap();
    assert_eq!(save_rule["then"]["additionalProperties"], false);
    has_required(
        save_rule,
        &[
            "operation_id",
            "base_revision",
            "base_generation",
            "name",
            "table",
        ],
    );
    let restore_rule = edit["allOf"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["if"]["properties"]["mode"]["const"] == "restore_history")
        .unwrap();
    assert_eq!(restore_rule["then"]["additionalProperties"], false);
    has_required(
        restore_rule,
        &[
            "operation_id",
            "base_revision",
            "base_generation",
            "generation",
            "revision",
        ],
    );

    assert!(query["properties"]["op"]["enum"]
        .as_array()
        .unwrap()
        .contains(&json!("identity_catalog")));
    let legacy_target = json!({"type":"object","required":["part","patch"]});
    let strict_target = named_target();
    assert_eq!(strict_target["required"], json!(["name", "group"]));
    assert_eq!(strict_target["additionalProperties"], false);
    assert_eq!(
        query["properties"]["target"],
        json!({"oneOf":[legacy_target, strict_target]})
    );
    let catalog_rule = query["allOf"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["if"]["properties"]["op"]["const"] == "identity_catalog")
        .unwrap();
    assert_eq!(catalog_rule["then"]["additionalProperties"], false);
    assert!(catalog_rule["then"].get("required").is_none());
    assert_eq!(
        catalog_rule["then"]["properties"],
        json!({"op":{},"target":strict_target})
    );
    assert_eq!(catalog_rule["else"]["properties"]["target"], legacy_target);

    assert_eq!(
        edit["properties"]["mode"]["enum"],
        json!([
            "create",
            "drawing",
            "split",
            "adopt",
            "trial",
            "shape_trial",
            "repair",
            "accept",
            "approve",
            "discard",
            "restore",
            "compose",
            "world_trial",
            "world_identity_trial",
            "world_accept",
            "world_discard",
            "world_restore",
            "world_compact",
            "save_calibration",
            "relink_calibration",
            "propose_calibration",
            "save_identity",
            "restore_history",
            "identity_trial",
            "identity_import",
            "identity_partition",
            "identity_link"
        ])
    );
    assert!(!query["properties"]["op"]["enum"]
        .as_array()
        .unwrap()
        .contains(&json!("identity_partition")));
    assert!(query["properties"].get("groups").is_none());

    assert_eq!(
        edit["properties"]["identity_id"]["pattern"],
        "^[0-9a-f]{16}$"
    );
    assert_eq!(edit["properties"]["target"], strict_target);
    let edit_variants = edit["properties"]["edit"]["oneOf"].as_array().unwrap();
    assert_eq!(edit_variants.len(), 6);
    let paint = &edit_variants[0];
    assert_eq!(paint["type"], "object");
    assert_eq!(paint["required"], json!(["kind", "rgb"]));
    assert_eq!(paint["additionalProperties"], false);
    assert_eq!(
        paint["properties"],
        json!({"kind":{"const":"paint"},"rgb":rgb()})
    );
    let deform = &edit_variants[1];
    assert_eq!(deform["type"], "object");
    assert_eq!(deform["required"], json!(["kind"]));
    assert_eq!(deform["additionalProperties"], false);
    assert_eq!(
        deform["anyOf"],
        json!([{"required":["drawing"]},{"required":["surface"]}])
    );
    assert_eq!(deform["properties"]["kind"], json!({"const": "deform"}));
    let drawing = &deform["properties"]["drawing"];
    assert_eq!(drawing["type"], "object");
    assert_eq!(drawing["required"], json!(["delta"]));
    assert_eq!(drawing["additionalProperties"], false);
    assert_eq!(
        drawing["properties"]["delta"],
        json!({"type":"array","minItems":2,"maxItems":2,"items":{"type":"integer","minimum":i32::MIN,"maximum":i32::MAX}})
    );
    assert_eq!(drawing["properties"]["shear_x"]["type"], "integer");
    assert_eq!(drawing["properties"]["shear_x"]["minimum"], i32::MIN);
    assert_eq!(drawing["properties"]["shear_x"]["maximum"], i32::MAX);
    assert_eq!(drawing["properties"]["shear_x"]["default"], 0);
    let surface = &deform["properties"]["surface"];
    assert_eq!(surface["type"], "object");
    assert_eq!(surface["required"], json!(["delta"]));
    assert_eq!(surface["additionalProperties"], false);
    assert_eq!(
        surface["properties"]["delta"],
        json!({"type":"array","minItems":3,"maxItems":3,"items":{"type":"number"}})
    );
    assert_eq!(surface["properties"]["shear_x"]["type"], "number");
    assert_eq!(surface["properties"]["shear_x"]["default"], 0);

    let flow = &edit_variants[2];
    assert_eq!(flow["type"], "object");
    assert_eq!(flow["required"], json!(["kind"]));
    assert_eq!(flow["additionalProperties"], false);
    assert_eq!(
        flow["anyOf"],
        json!([{"required":["drawing"]},{"required":["surface"]}])
    );
    assert_eq!(flow["properties"].as_object().unwrap().len(), 3);
    assert_eq!(flow["properties"]["kind"], json!({"const": "flow"}));
    let flow_desc = flow["description"].as_str().unwrap();
    assert!(flow_desc.contains("identity_summary.flow"));
    assert!(flow_desc.contains("also_affected"));
    assert!(flow_desc.contains("target_cells_after"));
    assert!(flow_desc.contains("skipped_material_edges"));
    let flow_drawing = &flow["properties"]["drawing"];
    assert_eq!(flow_drawing["type"], "object");
    assert_eq!(flow_drawing["required"], json!(["delta", "radius"]));
    assert_eq!(flow_drawing["additionalProperties"], false);
    assert_eq!(flow_drawing["properties"].as_object().unwrap().len(), 2);
    assert_eq!(
        flow_drawing["properties"]["delta"],
        drawing["properties"]["delta"]
    );
    assert_eq!(flow_drawing["properties"]["radius"]["type"], "integer");
    assert_eq!(flow_drawing["properties"]["radius"]["minimum"], 1);
    assert_eq!(flow_drawing["properties"]["radius"]["maximum"], u16::MAX);
    assert!(flow_drawing["description"]
        .as_str()
        .unwrap()
        .contains("canvas pixels"));
    let flow_surface = &flow["properties"]["surface"];
    assert_eq!(flow_surface["type"], "object");
    assert_eq!(
        flow_surface["required"],
        json!(["delta", "radius", "spacing"])
    );
    assert_eq!(flow_surface["additionalProperties"], false);
    assert_eq!(flow_surface["properties"].as_object().unwrap().len(), 3);
    assert_eq!(
        flow_surface["properties"]["delta"],
        surface["properties"]["delta"]
    );
    assert_eq!(flow_surface["properties"]["radius"]["type"], "number");
    assert_eq!(flow_surface["properties"]["radius"]["exclusiveMinimum"], 0);
    assert_eq!(flow_surface["properties"]["spacing"]["type"], "number");
    assert_eq!(flow_surface["properties"]["spacing"]["exclusiveMinimum"], 0);
    assert!(flow_surface["description"]
        .as_str()
        .unwrap()
        .contains("patch units"));

    let adapt = &edit_variants[3];
    assert_eq!(adapt["type"], "object");
    assert_eq!(adapt["required"], json!(["kind", "surface"]));
    assert_eq!(adapt["additionalProperties"], false);
    assert!(adapt.get("anyOf").is_none());
    assert_eq!(adapt["properties"].as_object().unwrap().len(), 3);
    assert_eq!(adapt["properties"]["kind"], json!({"const": "adapt"}));
    assert_eq!(
        adapt["properties"]["drawing"],
        flow["properties"]["drawing"]
    );
    let adapt_desc = adapt["description"].as_str().unwrap();
    assert!(adapt_desc.contains("identity_summary.adapt"));
    assert!(adapt_desc.contains("also_affected"));
    assert!(adapt_desc.contains("repaired_gaps"));
    assert!(adapt_desc.contains("stable"));
    let adapt_surface = &adapt["properties"]["surface"];
    assert_eq!(adapt_surface["type"], "object");
    assert_eq!(adapt_surface["required"], json!(["radius", "spacing"]));
    assert_eq!(adapt_surface["additionalProperties"], false);
    assert_eq!(adapt_surface["properties"].as_object().unwrap().len(), 5);
    assert_eq!(adapt_surface["properties"]["radius"]["type"], "number");
    assert_eq!(adapt_surface["properties"]["radius"]["exclusiveMinimum"], 0);
    assert_eq!(adapt_surface["properties"]["spacing"]["type"], "number");
    assert_eq!(
        adapt_surface["properties"]["spacing"]["exclusiveMinimum"],
        0
    );
    assert_eq!(adapt_surface["properties"]["passes"]["type"], "integer");
    assert_eq!(adapt_surface["properties"]["passes"]["minimum"], 1);
    assert_eq!(adapt_surface["properties"]["passes"]["maximum"], 6);
    assert_eq!(adapt_surface["properties"]["passes"]["default"], 6);
    assert_eq!(
        adapt_surface["properties"]["repair_gaps"]["type"],
        "boolean"
    );
    assert_eq!(adapt_surface["properties"]["repair_gaps"]["default"], false);
    assert_eq!(adapt_surface["properties"]["delta"]["type"], "array");
    assert_eq!(adapt_surface["properties"]["delta"]["minItems"], 3);
    assert_eq!(adapt_surface["properties"]["delta"]["maxItems"], 3);
    assert_eq!(
        adapt_surface["properties"]["delta"]["items"],
        json!({"type": "number"})
    );
    assert_eq!(
        adapt_surface["properties"]["delta"]["default"],
        json!([0, 0, 0])
    );
    assert!(adapt_surface["description"]
        .as_str()
        .unwrap()
        .contains("patch units"));

    let coordinate = &edit_variants[4];
    assert_eq!(coordinate["type"], "object");
    assert_eq!(coordinate["required"], json!(["kind", "members"]));
    assert_eq!(coordinate["additionalProperties"], false);
    assert_eq!(
        coordinate["anyOf"],
        json!([{"required":["drawing"]},{"required":["surface"]}])
    );
    assert_eq!(coordinate["properties"].as_object().unwrap().len(), 4);
    assert_eq!(
        coordinate["properties"]["kind"],
        json!({"const": "coordinate"})
    );
    assert_eq!(
        coordinate["properties"]["drawing"],
        flow["properties"]["drawing"]
    );
    let coord_members = &coordinate["properties"]["members"];
    assert_eq!(coord_members["type"], "array");
    assert_eq!(coord_members["minItems"], 1);
    assert_eq!(coord_members["uniqueItems"], true);
    assert_eq!(coord_members["items"], strict_target);
    let coord_desc = coordinate["description"].as_str().unwrap();
    assert!(coord_desc.contains("identity_summary.coordinate"));
    assert!(coord_desc.contains("also_affected"));
    assert!(coord_desc.contains("checked_links"));
    assert!(coord_desc.contains("max_observed_strain"));
    let coord_surface = &coordinate["properties"]["surface"];
    assert_eq!(coord_surface["type"], "object");
    assert_eq!(
        coord_surface["required"],
        json!(["delta", "radius", "spacing"])
    );
    assert_eq!(coord_surface["additionalProperties"], false);
    assert_eq!(coord_surface["properties"].as_object().unwrap().len(), 4);
    assert_eq!(
        coord_surface["properties"]["delta"],
        flow_surface["properties"]["delta"]
    );
    assert_eq!(
        coord_surface["properties"]["radius"],
        flow_surface["properties"]["radius"]
    );
    assert_eq!(
        coord_surface["properties"]["spacing"],
        flow_surface["properties"]["spacing"]
    );
    assert_eq!(coord_surface["properties"]["max_strain"]["type"], "number");
    assert_eq!(coord_surface["properties"]["max_strain"]["minimum"], 0);
    assert_eq!(coord_surface["properties"]["max_strain"]["maximum"], 1);
    assert_eq!(
        coord_surface["properties"]["max_strain"]["default"],
        json!(0.5)
    );
    assert!(coord_surface["description"]
        .as_str()
        .unwrap()
        .contains("patch units"));

    let relay = &edit_variants[5];
    assert_eq!(relay["type"], "object");
    assert_eq!(relay["required"], json!(["kind", "members", "rgb"]));
    assert_eq!(relay["additionalProperties"], false);
    assert!(relay.get("anyOf").is_none());
    assert_eq!(relay["properties"].as_object().unwrap().len(), 3);
    assert_eq!(relay["properties"]["kind"], json!({"const": "relay"}));
    assert_eq!(relay["properties"]["members"], *coord_members);
    assert_eq!(relay["properties"]["rgb"], rgb());
    let relay_desc = relay["description"].as_str().unwrap();
    assert!(relay_desc.contains("identity_summary.relay"));
    assert!(relay_desc.contains("also_affected"));
    assert!(relay_desc.contains("drawings_changed"));

    let groups = &edit["properties"]["groups"];
    assert_eq!(groups["type"], "array");
    assert_eq!(groups["minItems"], 2);
    assert_eq!(
        groups["items"],
        edit["properties"]["table"]["properties"]["links"]["properties"]["groups"]["items"]
    );
    assert_eq!(groups["items"], group());

    let edit_rules = edit["allOf"].as_array().unwrap();
    let gen_rule = edit_rules
        .iter()
        .find(|c| c["if"]["required"] == json!(["base_generation"]))
        .unwrap();
    assert_eq!(
        gen_rule["then"]["properties"]["mode"]["enum"],
        json!([
            "save_identity",
            "restore_history",
            "identity_trial",
            "identity_partition",
            "identity_link"
        ])
    );
    let pin_rule = edit_rules
        .iter()
        .find(|c| c["if"]["anyOf"] == json!([{"required":["identity_id"]},{"required":["target"]}]))
        .unwrap();
    assert_eq!(
        pin_rule["then"]["properties"]["mode"]["enum"],
        json!(["identity_trial", "identity_partition"])
    );
    let trial_rule = edit_rules
        .iter()
        .find(|c| c["if"]["properties"]["mode"]["const"] == "identity_trial")
        .unwrap();
    assert_eq!(trial_rule["then"]["additionalProperties"], false);
    let trial_desc = trial_rule["then"]["description"].as_str().unwrap();
    assert!(trial_desc.contains("paint/relay"));
    assert!(trial_desc.contains("deform/flow/adapt/coordinate"));
    has_required(
        trial_rule,
        &[
            "operation_id",
            "base_revision",
            "base_generation",
            "identity_id",
            "target",
            "edit",
        ],
    );
    assert_eq!(
        trial_rule["then"]["properties"],
        json!({"mode":{},"operation_id":{},"base_revision":{},"base_generation":{},"identity_id":{},"target":{},"edit":{},"add_goals":{}})
    );
    assert_eq!(trial_rule["else"]["not"]["required"], json!(["edit"]));

    let partition_rule = edit_rules
        .iter()
        .find(|c| c["if"]["properties"]["mode"]["const"] == "identity_partition")
        .unwrap();
    assert_eq!(partition_rule["then"]["additionalProperties"], false);
    has_required(
        partition_rule,
        &[
            "operation_id",
            "base_revision",
            "base_generation",
            "identity_id",
            "target",
            "groups",
        ],
    );
    assert_eq!(
        partition_rule["then"]["properties"],
        json!({"mode":{},"operation_id":{},"base_revision":{},"base_generation":{},"identity_id":{},"target":{},"groups":{}})
    );
    assert_eq!(partition_rule["else"]["not"]["required"], json!(["groups"]));
}

#[test]
fn identity_import_edit_schema_is_strict_and_reuses_split_input() {
    let query = super::query_schema();
    assert!(!query["properties"]["op"]["enum"]
        .as_array()
        .unwrap()
        .contains(&json!("identity_import")));
    assert!(query["properties"].get("regions").is_none());

    let edit = super::edit_schema();
    let modes = edit["properties"]["mode"]["enum"].as_array().unwrap();
    assert!(modes.contains(&json!("identity_import")));
    assert!(modes.contains(&json!("split")));

    // General split_input remains unchanged so legacy split still allows segments.parts[].tile_size.
    let split_input = super::split_input();
    assert_eq!(edit["properties"]["input"], split_input);
    let segments = split_input["oneOf"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["properties"]["kind"]["const"] == "segments")
        .unwrap();
    assert!(segments["properties"]["parts"]["items"]["properties"]
        .get("tile_size")
        .is_some());

    let regions = &edit["properties"]["regions"];
    assert_eq!(regions["minItems"], 1);
    assert_eq!(regions["items"]["required"], json!(["part", "group"]));
    assert_eq!(regions["items"]["additionalProperties"], false);

    let import_rule = edit["allOf"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["if"]["properties"]["mode"]["const"] == "identity_import")
        .unwrap();
    assert_eq!(import_rule["then"]["additionalProperties"], false);
    assert_eq!(
        import_rule["then"]["required"],
        json!(["entity_id", "input", "regions"])
    );
    let allowed = import_rule["then"]["properties"].as_object().unwrap();
    assert_eq!(allowed.len(), 7);
    for key in [
        "mode",
        "entity_id",
        "input",
        "regions",
        "policy",
        "license",
        "max_vxc_bytes",
    ] {
        assert!(allowed.contains_key(key), "missing allowed key {key}");
    }
    assert_eq!(
        allowed["input"],
        json!({"properties":{"parts":{"items":{"not":{"required":["tile_size"]}}}}})
    );
    assert_eq!(import_rule["else"]["not"]["required"], json!(["regions"]));
}

#[test]
fn world_identity_trial_and_draft_coverage_schemas_are_strict() {
    let query = super::query_schema();
    assert!(!query["properties"]["op"]["enum"]
        .as_array()
        .unwrap()
        .contains(&json!("world_identity_trial")));
    assert!(query["properties"].get("identity_edit").is_none());

    let draft_rule = query["allOf"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["if"]["properties"]["op"]["const"] == "identity_draft")
        .unwrap();
    let draft_desc = draft_rule["then"]["description"].as_str().unwrap();
    assert!(draft_desc.contains("capabilities.identity_form_nearest"));
    assert!(draft_desc.contains("capabilities.identity_form_coverage"));
    assert!(draft_desc.contains("coverage"));
    assert!(draft_desc.contains("Linear"));
    assert!(draft_desc.contains("drawing_mixed_ownership"));
    assert!(draft_desc.contains("legacy drawing nearest is unchanged"));

    let edit = super::edit_schema();
    let edit_rules = edit["allOf"].as_array().unwrap();
    let world_rule = edit_rules
        .iter()
        .find(|c| c["then"]["required"] == json!(["scene", "base_revision"]))
        .unwrap();
    assert!(world_rule["if"]["properties"]["mode"]["enum"]
        .as_array()
        .unwrap()
        .contains(&json!("world_identity_trial")));

    let identity_edit = &edit["properties"]["identity_edit"];
    assert_eq!(identity_edit["type"], "object");
    assert_eq!(identity_edit["additionalProperties"], false);
    assert_eq!(
        identity_edit["required"],
        json!([
            "actor",
            "scope",
            "base_generation",
            "identity_id",
            "target",
            "edit"
        ])
    );
    let nested_props = identity_edit["properties"].as_object().unwrap();
    assert_eq!(nested_props.len(), 6);
    assert_eq!(nested_props["actor"]["type"], "string");
    assert_eq!(nested_props["actor"]["minLength"], 1);
    assert_eq!(nested_props["scope"]["enum"], json!(["actor", "asset"]));
    assert!(nested_props["scope"].get("default").is_none());
    assert_eq!(nested_props["base_generation"]["type"], "integer");
    assert_eq!(nested_props["base_generation"]["minimum"], 1);
    assert_eq!(nested_props["identity_id"]["pattern"], "^[0-9a-f]{16}$");
    assert_eq!(nested_props["target"], named_target());
    assert_eq!(nested_props["edit"], named_edit());

    let world_identity_rule = edit_rules
        .iter()
        .find(|c| c["if"]["properties"]["mode"]["const"] == "world_identity_trial")
        .unwrap();
    assert_eq!(world_identity_rule["then"]["additionalProperties"], false);
    assert_eq!(
        world_identity_rule["then"]["required"],
        json!(["scene", "base_revision", "operation_id", "identity_edit"])
    );
    assert_eq!(
        world_identity_rule["then"]["properties"],
        json!({"mode":{},"scene":{},"base_revision":{},"operation_id":{},"identity_edit":{}})
    );
    assert_eq!(
        world_identity_rule["else"],
        json!({"not":{"required":["identity_edit"]}})
    );
}

#[test]
fn identity_action_match_and_link_schemas_are_strict() {
    let query = super::query_schema();
    let ops = query["properties"]["op"]["enum"].as_array().unwrap();
    assert!(ops.contains(&json!("identity_match")));
    assert!(!ops.contains(&json!("identity_link")));
    assert!(query["properties"].get("match_id").is_none());

    let expected_matching = action_match();
    assert_eq!(query["properties"]["matching"], expected_matching);
    assert_eq!(expected_matching["type"], "object");
    assert_eq!(
        expected_matching["required"],
        json!(["identity_id", "target", "destinations"])
    );
    assert_eq!(expected_matching["additionalProperties"], false);
    assert_eq!(
        expected_matching["properties"]["identity_id"]["pattern"],
        "^[0-9a-f]{16}$"
    );
    assert_eq!(expected_matching["properties"]["target"], named_target());
    let destinations = &expected_matching["properties"]["destinations"];
    assert_eq!(destinations["type"], "array");
    assert_eq!(destinations["minItems"], 1);
    assert_eq!(destinations["uniqueItems"], true);
    let dest_item = &destinations["items"];
    assert_eq!(dest_item["type"], "object");
    assert_eq!(dest_item["required"], json!(["name", "action", "beat"]));
    assert_eq!(dest_item["additionalProperties"], false);
    assert!(dest_item["properties"].get("cells").is_none());
    assert_eq!(dest_item["properties"]["beat"]["type"], "integer");
    assert_eq!(dest_item["properties"]["beat"]["minimum"], 0);

    let match_rule = query["allOf"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["if"]["properties"]["op"]["const"] == "identity_match")
        .unwrap();
    assert_eq!(match_rule["then"]["additionalProperties"], false);
    assert_eq!(
        match_rule["then"]["required"],
        json!(["revision", "matching"])
    );
    assert_eq!(
        match_rule["then"]["properties"],
        json!({"op":{},"revision":revision(),"matching":{}})
    );
    assert_eq!(match_rule["else"], json!({"not":{"required":["matching"]}}));
    let match_desc = match_rule["then"]["description"].as_str().unwrap();
    for term in [
        "capabilities.identity_action_match",
        "generation",
        "match_id",
        "shared_frame",
        "shared_tile",
        "unique_patch",
        "ambiguous",
        "no_match",
        "hidden",
        "conflict",
        "insufficient_context",
        "members",
        "identity_link",
        "relay",
    ] {
        assert!(match_desc.contains(term), "missing term {term}");
    }
    let match_examples = match_rule["then"]["examples"].as_array().unwrap();
    assert_eq!(match_examples.len(), 1);
    let parsed_match: voxlet_authoring::identity::ActionMatch =
        serde_json::from_value(match_examples[0]["matching"].clone()).unwrap();
    assert_eq!(parsed_match.identity_id, "fedcba9876543210");
    assert_eq!(parsed_match.target.name, "seed");
    assert_eq!(parsed_match.target.group, "g");
    assert_eq!(parsed_match.destinations.len(), 1);
    assert_eq!(parsed_match.destinations[0].name, "walk0");
    assert_eq!(parsed_match.destinations[0].action, "walk");
    assert_eq!(parsed_match.destinations[0].beat, 0);

    let edit = super::edit_schema();
    let modes = edit["properties"]["mode"]["enum"].as_array().unwrap();
    assert!(modes.contains(&json!("identity_link")));
    assert!(!modes.contains(&json!("identity_match")));
    assert_eq!(edit["properties"]["matching"], expected_matching);
    assert_eq!(edit["properties"]["match_id"]["pattern"], "^[0-9a-f]{16}$");

    let link_rule = edit["allOf"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["if"]["properties"]["mode"]["const"] == "identity_link")
        .unwrap();
    assert_eq!(link_rule["then"]["additionalProperties"], false);
    assert_eq!(
        link_rule["then"]["required"],
        json!([
            "operation_id",
            "base_revision",
            "base_generation",
            "matching",
            "match_id"
        ])
    );
    assert_eq!(
        link_rule["then"]["properties"],
        json!({"mode":{},"operation_id":{},"base_revision":{},"base_generation":{},"matching":{},"match_id":{}})
    );
    assert_eq!(
        link_rule["else"],
        json!({"not":{"anyOf":[{"required":["matching"]},{"required":["match_id"]}]}})
    );
    let link_desc = link_rule["then"]["description"].as_str().unwrap();
    for term in [
        "capabilities.identity_action_match",
        "base_generation",
        "match_id",
        "identity_partition",
        "report.members",
        "relay",
    ] {
        assert!(link_desc.contains(term), "missing term {term}");
    }
    let link_examples = link_rule["then"]["examples"].as_array().unwrap();
    assert_eq!(link_examples.len(), 1);
    let _: voxlet_authoring::repository::Command =
        serde_json::from_value(link_examples[0].clone()).unwrap();
}
