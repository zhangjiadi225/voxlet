mod drawing;
#[cfg(test)]
mod driver_tests;
mod drivers;
mod identity;
mod motion_links;
mod staging;

use super::{SchemaDoc, ENTITY_SCHEMA_VERSION};
use serde_json::{json, Value};

pub(super) const LIVE_SOURCE: SchemaDoc = SchemaDoc {
    kind: "entity-source",
    summary: "Editable entity source with pixel layers, particle surfaces, tracks and drivers",
    used_by: "voxlet entity build <entity.json> --out project --checks checks.json",
    schema: live_source_schema,
    example: live_source_example,
};
pub(super) const QUERY: SchemaDoc = SchemaDoc {
    kind: "entity-query",
    summary: "Measure decoded geometry, playback, visibility or candidate evidence",
    used_by: "voxlet entity query <project> --request request.json | voxlet_entity_query",
    schema: query_schema,
    example: || json!({"op":"trace","rep":"front","action":"swing","marker":{"part":"bar"},"times_ms":[0,150,300]}),
};
pub(super) const EDIT: SchemaDoc = SchemaDoc {
    kind: "entity-edit",
    summary: "Create or edit a versioned entity under frozen checks",
    used_by: "voxlet entity edit <project> --request request.json | voxlet_entity_edit",
    schema: edit_schema,
    example: || {
        json!({"mode":"trial","operation_id":"offset","base_revision":"replace_with_current_revision",
        "changes":[{"rep":"front","ops":[{"op":"shift_layer","part":"bar","action":"swing","beat":1,"delta_px":[1,0]}]}]})
    },
};

#[cfg(test)]
pub(crate) fn source_example() -> Value {
    json!({"schema_version":ENTITY_SCHEMA_VERSION,"entity_id":"pendulum","parts":{"bar":{"role":"lever","limits_deg":[-80,80]}},
    "actions":{"swing":{"beats_ms":[0,150,300],"angles_deg":{"bar":[0,45,0]}}},
    "representations":{
        "front":{"kind":"pixels","canvas":[8,8],"palette":{"a":"#50adff"},
            "layers":[{"part":"bar","offset":[4,2],"pivot":[0.5,0.5],"frames":[["a","a","a","a"]]}]},
        "solid":{"kind":"surface","spacing":0.3,"nodes":{"bar":{"offset":[0,0,5],"axis":[0,1,0],"patches":{
            "rod":{"center":[0,0,-1.5],"material":{"rgb":[80,173,255]},"shape":{"kind":"box","size":[1,1,4]}}
        }}}}
    }})
}
pub(crate) fn source_schema() -> Value {
    json!({"type":"object","required":["schema_version","entity_id","parts","representations"],"properties":{
        "schema_version":{"const":ENTITY_SCHEMA_VERSION},"entity_id":{"type":"string"},"display_name":{"type":"string"},"license":{"type":"string"},
        "tags":{"type":"array","items":{"type":"string"}},
        "parts":{"type":"object","additionalProperties":{"type":"object","required":["role"],"properties":{
            "role":{"type":"string"},"parent":{"type":"string"},"side":{"type":"string"},"tags":{"type":"array","items":{"type":"string"}},
            "locked":{"type":"array","items":{"enum":["color","motion","shape"]}},
            "limits_deg":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"number"}}}}},
        "sockets":{"type":"object","additionalProperties":{"type":"object","required":["parent","options"],
            "properties":{"parent":{"type":"string"},"options":{"type":"object","additionalProperties":{"type":"string"},"description":"Option ID to direct child part ID."},"default":{"type":["string","null"]}}}},
        "actions":{"type":"object","additionalProperties":{"type":"object","required":["beats_ms"],"additionalProperties":false,"properties":{
            "beats_ms":{"type":"array","minItems":2,"items":{"type":"integer","minimum":0}},
            "angles_deg":{"type":"object","additionalProperties":{"type":"array","items":{"type":"number"}}},"looped":{"type":"boolean"}}}},
        "representations":{"type":"object","additionalProperties":{"oneOf":[
            {"type":"object","required":["kind","canvas","layers","palette"],"properties":{"kind":{"const":"pixels"},"layers":{"type":"array","items":{"type":"object","required":["part","offset","frames"],"properties":{"poses":{"type":"object","description":"Maps local names to layer keys with frame, shift and hidden. Used for cross-asset animation."}}}}}},
            {"type":"object","required":["kind","nodes","spacing"],"properties":{"kind":{"const":"surface"},"spacing":{"type":"number","exclusiveMinimum":0},"nodes":{"type":"object","description":"One node per part. Offset is the rest pivot in parent coordinates. Axis sets the local hinge direction. Optional binding with kind blend, start and end in part coordinates transfers parent influence to the child. Patches carry center, rotation_deg, material and shape (box, plane, cylinder, revolve or points)."}}}
        ]}}
    }})
}
#[cfg(test)]
fn timed_source_example() -> Value {
    let mut doc = source_example();
    doc["actions"]["swing"] = json!({
        "beats_ms":[0,150,300],
        "tracks":{"bar":{"kind":"angle","keys":[
            {"ms":0,"deg":0},{"ms":75,"deg":32},{"ms":150,"deg":45},{"ms":300,"deg":0}
        ]}}
    });
    doc
}

fn motion_key(trs: bool) -> Value {
    let ms = json!({"type":"integer","minimum":0,"maximum":u32::MAX});
    let ease = json!({"oneOf":[{"enum":["ease_in","ease_out","ease_in_out"]},
        {"type":"array","minItems":4,"maxItems":4,"items":{"type":"number","minimum":0,"maximum":1}}],
        "description":"Incoming timing curve. Omit on the initial key and for linear motion."});
    if !trs {
        return json!({"type":"object","required":["ms","deg"],"additionalProperties":false,
            "properties":{"ms":ms,"deg":{"type":"number"},"ease":ease}});
    }
    let vector = |n, items: Value| json!({"type":"array","minItems":n,"maxItems":n,"items":items});
    json!({"type":"object","required":["ms","translation","rotation_quat","scale"],"additionalProperties":false,
        "properties":{"ms":ms,"ease":ease,
            "path":{"type":"object","required":["controls"],"additionalProperties":false,
              "properties":{"controls":vector(2,vector(3,json!({"type":"number"}))),"orient":{"type":"boolean"}}},
            "translation":vector(3,json!({"type":"number"})),
            "rotation_quat":vector(4,json!({"type":"number"})),
            "scale":vector(3,json!({"type":"number","exclusiveMinimum":0}))}})
}

fn timed_source_schema() -> Value {
    let mut schema = source_schema();
    let joint = |kind: &str| {
        json!({"type":"object","required":["kind","keys"],"additionalProperties":false,
        "properties":{"kind":{"const":kind},"keys":{"type":"array","minItems":2,"items":motion_key(kind == "trs")}}})
    };
    let action = &mut schema["properties"]["actions"]["additionalProperties"];
    action["properties"]["tracks"] = json!({"type":"object","additionalProperties":joint("angle"),
        "description":"Shared hinge tracks. Ordered integer milliseconds from zero to the last beat. No overlapping sources."});
    action["properties"]["motion_links"] = motion_links::schema();
    action["properties"]["representation_tracks"] = json!({"type":"object","additionalProperties":{
        "type":"object","minProperties":1,"additionalProperties":{"oneOf":[joint("angle"),joint("trs")]}},
        "description":"Representation then part. TRS keys require a surface, local rest transforms and a unit XYZW quaternion."});
    schema
}

fn driver_source_schema() -> Value {
    let mut schema = timed_source_schema();
    drivers::extend_source(&mut schema);
    schema
}

fn live_source_example() -> Value {
    // A one-pixel straight RGBA8 drawing shared by two articulated parts.
    let png = voxlet_compiler::pipelines::sprite::parts::PngTile::from_rgba(
        1,
        1,
        &[30, 60, 90, 255],
        [0, 0],
    )
    .expect("one-pixel drawing")
    .png;
    json!({"schema_version":ENTITY_SCHEMA_VERSION,"entity_id":"hinge",
        "parts":{"bar":{"role":"joint"},"tip":{"role":"tip","parent":"bar"}},
        "actions":{"swing":{"beats_ms":[0,150,300],"tracks":{"bar":{"kind":"angle","keys":[
            {"ms":0,"deg":0},{"ms":75,"deg":45},{"ms":300,"deg":0}
        ]}}}},
        "representations":{"front":{"kind":"pixels","canvas":[8,8],"live":{
            "tiles":{"a":{"png":png,"origin":[3,3]},"b":{"png":png,"origin":[3,4]}},
            "layers":[{"part":"bar","pivot":[3.5,3.5],"frames":["a"]},
                {"part":"tip","pivot":[3.5,4.5],"frames":["b"],"sampling":"nearest",
                 "anchors":{"end":[3.5,5]},"keys":{"swing":[{},{"hidden":true},{}]}}]
        }}}
    })
}

fn live_source_schema() -> Value {
    let mut schema = driver_source_schema();
    let props = &mut schema["properties"];
    props["actions"]["additionalProperties"]["properties"]["representation_tracks"]["description"] =
        json!("Representation then part. Live layer transforms use XY pixel shifts, Z rotation and XY scale relative to rest.");
    let xy = json!({"type":"array","minItems":2,"maxItems":2,"items":{"type":"number"}});
    let tile = drawing::tile();
    let key = json!({"type":"object","additionalProperties":false,"properties":{
        "frame":{"type":"integer","minimum":0,"maximum":65534},"hidden":{"type":"boolean"}}});
    let layer = json!({"type":"object","required":["part","pivot","frames"],"additionalProperties":false,
        "properties":{"part":{"type":"string"},"pivot":xy,"anchors":{"type":"object","additionalProperties":xy},
        "sampling":{"enum":["linear","nearest"]},"frames":{"type":"array","minItems":1,"items":{"type":"string"}},
        "mask":{"type":"string","description":"ID of an unmasked part whose animated alpha clips this layer."},
        "mask_only":{"type":"boolean","description":"Draw this part only as a mask for other layers."},
        "keys":{"type":"object","additionalProperties":{"type":"array","items":key}}}});
    let views = &mut props["representations"]["additionalProperties"]["oneOf"];
    views[0]["not"] = json!({"required":["live"]});
    views.as_array_mut().unwrap().push(json!({
        "type":"object","required":["kind","canvas","live"],"properties":{
            "kind":{"const":"pixels"},"canvas":xy,"world_height":{"type":["number","null"],"exclusiveMinimum":0},
            "live":{"type":"object","required":["tiles","layers"],"additionalProperties":false,
                "properties":{"tiles":{"type":"object","additionalProperties":tile},
                "layers":{"type":"array","minItems":1,"items":layer,
                    "description":"Back to front. Pivots and anchors are in original canvas pixels, Y down."}}}
        }
    }));
    schema
}

fn region_options() -> Value {
    json!({"type":"object","properties":{
        "grid":{"type":"array","description":"Columns and rows in a raster sheet, read left-to-right and top-to-bottom. Omit to propose a grid from transparent gutters with sprite_plan. For regions the default is one cell."},
        "frame_ms":{"type":"integer","minimum":1,"maximum":u32::MAX,"description":"sprite_plan only. Explicit duration per cell for proposed editable keys. Review region_options, then pass them to regions as options."},
        "seed":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"integer","minimum":0,"maximum":65535},"description":"sprite_plan only. Track a visible first-cell pixel [x,y] until its region no longer translates uniquely."},
        "include_runs":{"type":"boolean","description":"sprite_plan only. Include exact nontransparent runs [row, left, exclusive right] in each cell."},
        "group":{"enum":["alpha","rgba"],"description":"Four-connected nontransparent pixels or exact-color components."},
        "confirm":{"type":"object","required":["source_id","entity_id","rep","parts"],"properties":{
            "source_id":{"type":"string"},"entity_id":{"type":"string"},"rep":{"type":"string"},
            "parts":{"type":"array","description":"Ordered parts, each with part, role, optional side and parent, regions (IDs per frame), and optional pivots (canvas positions per frame)."},
            "clip":{"type":"object","required":["action","edges_ms"],"description":"For multiple frames, name the action and supply one start per frame plus the end time. Optional looped flag."}
        }}
    }})
}

fn probe_region_schema() -> Value {
    let rect = json!({"type":"array","minItems":4,"maxItems":4,"items":{"type":"integer","minimum":0},
        "description":"[x,y,width,height] with positive dimensions inside the viewport."});
    json!({"type":"object","description":"Top-left pixel coordinates. Groups of projected particle hits on named points return a selection for split or draw. Misses and ambiguous pixels are separate.",
    "oneOf":[
        {"required":["kind","at"],"additionalProperties":false,"properties":{
            "kind":{"const":"point"},"at":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"integer","minimum":0}}}},
        {"required":["kind","rect"],"additionalProperties":false,"properties":{"kind":{"const":"rect"},"rect":rect}},
        {"required":["kind","rect","rows"],"additionalProperties":false,"properties":{
            "kind":{"const":"mask"},"rect":rect,"rows":{"type":"array","minItems":1,"items":{"type":"string","pattern":"^[01]+$"},
                "description":"One binary string per row matching the rectangle. Select at least one pixel with 1."}}}
    ]})
}

fn probe_details() -> Value {
    json!({"type":"boolean","default":false,"description":"Include individual point IDs or generated patch samples with section and UV."})
}

fn selection_schema() -> Value {
    json!({
        "type":"object","required":["by"],
        "description":"Resolve leftmost once in the named camera. Keep the selected actor ID for subsequent views. Put sample times on inspection.",
        "oneOf":[
            {"additionalProperties":false,"required":["actor"],
             "properties":{"by":{"const":"id"},"actor":{"type":"string"}}},
            {"additionalProperties":false,"required":["camera"],
             "properties":{"by":{"const":"leftmost"},"camera":{"type":"string"},"asset":{"type":["string","null"]}}}
        ]
    })
}

fn inspection_schema() -> Value {
    let endpoint = json!({"type":"object","required":["actor","marker"],"additionalProperties":false,
        "properties":{"actor":{"type":"string"},"marker":{"type":"object","required":["part"],
            "properties":{"part":{"type":"string"},"anchor":{"type":["string","null"]},"particle":{"type":"object"}}}}});
    let probe = json!({"type":"object","required":["kind"],"properties":{
        "kind":{"enum":["visibility","span","ray","passage","separation","support","distance","probe_region"]},
        "region":probe_region_schema(),"details":probe_details(),
        "subject":{"type":["object","null"],"required":["actor"],"additionalProperties":false,
            "description":"Restrict particle geometry to an actor, optionally a part and its patch. Required for probe_region in a mixed scene.",
            "properties":{"actor":{"type":"string"},"part":{"type":["string","null"]},"patch":{"type":["string","null"]}},
            "if":{"required":["patch"],"properties":{"patch":{"type":"string"}}},"then":{"required":["part"],"properties":{"part":{"type":"string"}}}}
    },"if":{"properties":{"kind":{"const":"probe_region"}}},"then":{"required":["region"],"not":{"required":["map"]}},
        "else":{"if":{"properties":{"kind":{"const":"distance"}}},"then":{
            "description":"World distance between two distinct markers on one or two actors. Delta points from first to second.",
            "required":["first","second"],"additionalProperties":false,
            "properties":{"kind":{},"first":endpoint,"second":endpoint}}}});
    json!({"type":"object","description":"Check every camera and time. Match expectations to probe IDs. A clip expectation only needs actor and action.",
        "if":{"properties":{"summary_only":{"const":true}},"required":["summary_only"]},"then":{"required":["expect"],"properties":{"expect":{"minProperties":1}}},
        "properties":{"selection":selection_schema(),"site_filter":site_filter(),"markers":{"type":"array"},"views":{"type":"array"},"viewport":{"type":"array"},
        "summary_only":{"type":"boolean","default":false,"description":"Return counts, first issue and peak distance per expectation. Samples all requested views and times."},
        "times_ms":{"type":"array"},"detail":{"enum":["full","coarse"]},
        "probes":{"type":"object","additionalProperties":probe},
        "expect":{"type":"object","additionalProperties":{"type":"object","required":["kind"],"properties":{
            "kind":{"enum":["visible","clear","hit","separated","fits","supported","within","clip"]},"actor":{"type":"string"},"action":{"type":"string"},
            "part":{"type":"string"},"patch":{"type":"string"},"point_id":{"type":"string"},"min_pixels":{"type":"integer","minimum":1}},
            "if":{"properties":{"kind":{"const":"within"}}},"then":{"required":["tolerance"],"properties":{"tolerance":{"type":"number","minimum":0,"description":"Maximum marker distance in world units, inclusive."}}}}}}})
}

fn motion_goal() -> Value {
    let marker = json!({"type":"object","required":["part"],"properties":{
        "part":{"type":"string"},"anchor":{"type":"string"},"particle":{"type":"object"}}});
    json!({"type":"object","additionalProperties":false,
    "description":"Measure alternating excursions between different parts relative to the window start. The last sample must return to rest. Use trace for one-way travel.",
    "required":["action","moving","reference","window_ms","axis","min_excursion","cycles","return_tolerance"],
    "properties":{
        "action":{"type":"string"},"moving":marker,"reference":marker,
        "window_ms":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"integer","minimum":0}},
        "axis":{"type":"array","minItems":3,"maxItems":3,"items":{"type":"number"},"description":"Nonzero vector in the reference part's axes."},
        "cycles":{"type":"integer","minimum":1,"description":"Each cycle crosses the positive threshold, then the negative threshold."},
        "min_excursion":{"type":"number","exclusiveMinimum":0},
        "return_tolerance":{"type":"number","minimum":0,"description":"Must be smaller than min_excursion."}
    }})
}

fn policy_schema() -> Value {
    json!({"type":"object","properties":{
        "rules":{"type":"object","additionalProperties":{"type":"object","required":["rep","kind"],"properties":{
            "rep":{"type":"string"},"kind":{"enum":["motion","join","fit","ray","posed_ray","pixel_contact","coverage","visible","separation"]},
            "goal":motion_goal(),
            "action":{"type":"string"},"beat":{"type":"integer","minimum":0},"first":{"type":"string"},"second":{"type":"string"},
            "origin":{"type":"array"},"direction":{"type":"array"},"expect":{"type":"object"}}}},
        "visual_review":{"type":"boolean"},
        "views":{"type":"object","additionalProperties":{"type":"object","required":["rep","action","time_ms","view_deg","size"],
            "properties":{"full_detail":{"type":"boolean","description":"Require every draw at the full point count."}}}}
    }})
}

pub(crate) fn live_edit_schema() -> Value {
    let unit = json!({"type":"number","minimum":0,"maximum":1});
    let stroke = json!({"type":"object","required":["asset","part","patch","id","point_ids","material"],"additionalProperties":false,
        "properties":{"asset":{"type":"string"},"part":{"type":"string"},"patch":{"type":"string"},"id":{"type":"string"},
            "point_ids":{"type":"array","items":{"type":"string"},"minItems":1,"uniqueItems":true},
            "material":{"type":"object","required":["rgb"],"additionalProperties":false,
                "properties":{"rgb":{"type":"array","minItems":3,"maxItems":3,"items":{"type":"integer","minimum":0,"maximum":255}},
                "metallic":unit,"roughness":unit,"emissive":unit}}}});
    json!({"type":"object","additionalProperties":false,"description":"An atomic preview of complete actor upserts, removals and ordered paint strokes on resident assets.",
        "properties":{
            "actors":{"type":"object","additionalProperties":{"type":"object","required":["asset"],
                "description":"Complete cast instance. Use an asset and equipment combination from the loaded cast.",
                "properties":{"asset":{"type":"string"},"position":{"type":"array","minItems":3,"maxItems":3,"items":{"type":"number"}},
                    "yaw_deg":{"type":"number"},"scale":{"type":"number","exclusiveMinimum":0},
                    "phase_ms":{"type":"integer","minimum":0},"sync_group":{"type":["string","null"]},"action":{"type":"string"},"equipment":{"type":"object"}}}},
            "remove_actors":{"type":"array","items":{"type":"string"},"uniqueItems":true},
            "paint":{"description":"One stroke or a nonempty array. Use distinct IDs per asset. Later strokes replace earlier materials.",
                "oneOf":[stroke,{"type":"array","minItems":1,"items":stroke}]}
        }
    })
}

pub(crate) fn site_filter() -> Value {
    json!({"type":"object","additionalProperties":false,"description":"Filter named sites by use and occupancy. Rank by distance from the near actor. Unresolved markers stay separate.",
        "properties":{"near":{"type":"string"},"purpose":{"type":"string"},"available_only":{"type":"boolean"}}})
}

pub(crate) fn query_schema() -> Value {
    let mut schema = json!({"type":"object","required":["op"],"properties":{
        "op":{"enum":["preview_cpu","budget","world_history","world_sites","world_changes","world_delta","world_preview","describe","artifacts","source","surface_sources","neighborhood","sprite_plan","regions","find","checks","action","history","trial","pixel","pixel_colors","pick","probe_region","section","coverage","fit","motion","trace","render","scene","scene_render","calibration_deviation","shape_math"]},
        "base_scene_id":{"type":"string","pattern":"^[0-9a-f]{16}$","description":"For world_delta or world_preview supply the published scene_id."},
        "options":region_options(),
        "map":{"type":["object","boolean"],"description":"For regions, supply an object with a zero-based frame and optional ids for an indexed preview. For native probe_region, true saves a cropped ID map and returns image metadata."},
        "actor":{"type":"string"},"camera":{"type":"string"},"time_ms":{"type":"integer","minimum":0},
        "inspection":inspection_schema(),
        "rep":{"type":"string","description":"One representation for source, trace or a probe. Omit for action and describe. For render use reps."},"selector":{"type":"object","description":"Filter by id, role, side, tag or under."},
        "part":{"type":"string"},"frame":{"type":"integer","minimum":0,"description":"Optional source frame index for the named pixel layer."},
        "patch":{"type":"string","description":"Name of the source patch on a particle node."},"point_id":{"type":"string","description":"A persistent raw point ID within this patch."},
        "seed":{"type":"string","description":"Named source point on the selected patch."},
        "radius":{"type":"number","exclusiveMinimum":0,"description":"Distance along compatible oriented neighbors, in local units."},
        "filter":{"type":"object","description":"Find by tags, part selector, license, revision, representations, actions, transactional, approved and reviewed."},
        "pattern":{"type":"object","required":["beats_ms","tracks"],"description":"Optional action pattern. Tracks use target role and side selectors, angles_deg or poses (one pose name per beat), and optional parent and axis requirements. Contacts carry first and second selectors and the beat. Check goal_scope and add_goals on the target."},
        "operation_id":{"type":"string"},"action":{"type":"string"},"beat":{"type":"integer","minimum":0},
        "canvas":{"type":"array","description":"[x,y] pixels"},"origin":{"type":"array"},"direction":{"type":"array"},"normal":{"type":"array"},
        "detail":{"enum":["full","coarse"]},"marker":{"type":"object","required":["part"],"description":"Select pivot by part, add anchor for a fixed attachment, or particle to follow a decoded point instead. Use kind point with patch and point_id, or kind sample with patch, section and exact uv."},
        "goal":motion_goal(),"target":{"type":"object","required":["part","patch"]},"ring":{"type":"object"},"shaft":{"type":"object"},
        "times_ms":{"type":"array","items":{"type":"integer","minimum":0}},"views_deg":{"type":"array"},
        "reps":{"type":"array","items":{"type":"string"},"description":"For render use a list even for a single representation. Omit to render all."},"compare_part":{"type":"string"}
    }});
    schema["properties"]["recording"] = json!({"type":"object","required":["scene_id","events"],"additionalProperties":false,
        "description":"world_sites only. Replay host inputs at time_ms against a published scene_id. No current base_revision is issued.",
        "properties":{"scene_id":{"type":"string"},"events":{"type":"array","items":{"type":"object",
            "required":["time_ms","seq","kind"],"properties":{"time_ms":{"type":"integer","minimum":0},"seq":{"type":"integer","minimum":0},
            "kind":{"type":"object","required":["kind"],"properties":{"kind":{"enum":["play_clip","seek_clip","set_param","clear_param","camera_view"]}}}}}}}});
    schema["properties"]["index"] = json!({"type":"integer","minimum":1,"description":"world_changes compares history[index-1] to history[index]. Omit for the latest transition."});
    schema["properties"]["edit"] = live_edit_schema();
    schema["properties"]["max_surface_bytes"] = json!({"type":"integer","minimum":0,"description":"Estimated packed point and skin buffer budget. Excludes morph tables, render targets and scratch buffers."});
    schema["properties"]["max_vxc_bytes"] = json!({"type":"integer","minimum":0,"description":"Optional byte warning for budget and preview_cpu. No frame rate is inferred."});
    schema["properties"]["particle_budget"] = json!({"type":"integer","minimum":0,"maximum":u32::MAX,"description":"For render and scene_render inspect image.capture.allocations for actual counts. For budget and preview_cpu this warns on full-detail demand."});
    schema["properties"]["size"] = json!({"type":"array","minItems":2,"maxItems":2,"items":{"type":"integer","minimum":1},"description":"[width,height] in pixels. For render or scene_render each dimension must be 16..4096. Check difference_edges on comparisons. If the subject touches the left or right edge, widen both images and compare again."});
    schema["properties"]["region"] = probe_region_schema();
    schema["properties"]["preview"] = json!({
        "type":"object","additionalProperties":false,
        "description":"Read-only single-actor draft preview. Use the library as path, not the saved scene or project. Do not pass top-level draft. Pinned sources must be available. This cannot publish the candidate or supply project approval.",
        "required":["scene","scene_id","actor","operation_id","candidate_revision"],
        "properties":{
            "scene":{"type":"string","minLength":1,"description":"Saved scene directory relative to the library."},
            "scene_id":{"type":"string","minLength":1,"description":"Content ID from compose or the original scene query."},
            "actor":{"type":"string","minLength":1,"description":"Exact instance to replace. Resolve selection once on the original scene."},
            "operation_id":{"type":"string","minLength":1,"description":"Open trial in that actor's project."},
            "candidate_revision":{"type":"string","minLength":1,"description":"Copy entry.candidate_revision from the trial."}
        }
    });
    let pixel =
        json!({"type":"array","minItems":2,"maxItems":2,"items":{"type":"integer","minimum":0}});
    schema["properties"]["fitting_mode"] = json!({"type":"boolean","default":false,
        "description":"Set true during fitting to exclude holdout views and labels. Only a full replay can supply review evidence."});
    schema["properties"]["point_budget"] = json!({"type":"integer","minimum":1,"maximum":u32::MAX,
        "description":"Must match the particle_budget frozen in each selected calibration view."});
    schema["properties"]["bindings"] = json!({"type":"object","description":"Validation anchor ID to a part, named anchor or particle marker.",
        "additionalProperties":schema["properties"]["marker"]});
    schema["properties"]["labels"] = json!({"type":"object","description":"Optional annotation sets indexed by view ID.",
    "additionalProperties":{"type":"object","additionalProperties":false,"properties":{
        "conflicts":{"type":"array","items":{"type":"string"}},
        "fine_lines":{"type":"array","items":{"type":"object","required":["part","pixels"],"additionalProperties":false,
            "properties":{"part":{"type":"string"},"pixels":{"type":"array","items":pixel}}}},
        "occlusions":{"type":"array","items":{"type":"object","required":["at","pair","expected_front"],"additionalProperties":false,
            "properties":{"at":pixel,"pair":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"string"}},"expected_front":{"type":"string"}}}}
    }}});
    schema["properties"]["details"] = probe_details();
    schema["properties"]["revision"] = json!({"type":"string","description":"For probe_region, shape_math, surface_sources and identity_match, reject a different source revision."});
    schema["properties"]["parts"] = json!({"type":"array","items":{"type":"string","minLength":1},"minItems":1,
        "uniqueItems":true,"description":"For surface_sources, use distinct original node IDs from one representation."});
    schema["properties"]["task"] = json!({
        "type":"object","additionalProperties":false,"required":["kind"],
        "description":"Read-only geometry. Use kind guide for input examples. Use path - for standalone form, section_fit, multiview, loft, project, warp or sheet coordination without source bindings. Read layer_profile from the original rest drawing.",
        "properties":{
            "kind":{"enum":voxlet_authoring::shape_math::KINDS},
            "input":{"type":"object","description":"Fit calibrated points and contours, loft stations, project handles, deform drawings, measure samples, survey two scalar morph ranges, coordinate many controls across actions and sheets or estimate local morphs."},
            "attach":{"type":"object","required":["rep","part","patch","material"],"description":"Loft only. Propose adding a new named point patch."}
        },
        "if":{"properties":{"kind":{"const":"guide"}}},
        "then":{"not":{"anyOf":[{"required":["input"]},{"required":["attach"]}]}},
        "else":{"required":["input"]},
        "allOf":[{"if":{"required":["attach"]},"then":{"properties":{"kind":{"const":"loft"}}}}]
    });
    schema["properties"]["view_deg"] = json!({"type":"array","minItems":2,"maxItems":2,"items":{"type":"number"},"description":"[yaw,pitch] in degrees for probe_region."});
    schema["if"] = json!({"properties":{"op":{"const":"probe_region"}}});
    schema["then"] = json!({"required":["rep","action","time_ms","size","region"],
        "properties":{"detail":{"default":"full"},"map":{"type":"boolean","default":false}},
        "if":{"required":["patch"]},"then":{"required":["part"]}});
    schema["else"] = json!({"properties":{"map":{"type":"object"}}});
    schema["allOf"] = json!([{"if":{"required":["preview"]},"then":{"properties":{"op":{"enum":["scene","scene_render","preview_cpu","budget"]}}}},
        {"if":{"properties":{"op":{"const":"shape_math"}}},
         "then":{"required":["task"],"additionalProperties":false,"properties":{"op":{},"revision":{},"task":{}}},
         "else":{"not":{"required":["task"]}}},
        {"if":{"properties":{"op":{"const":"world_sites"}}},"then":{"additionalProperties":false,
            "properties":{"op":{},"filter":site_filter(),"time_ms":{},"camera":{},"recording":{}},"not":{"required":["recording","camera"]}}},
        {"if":{"properties":{"op":{"const":"world_changes"}}},"then":{"additionalProperties":false,"properties":{"op":{},"index":{}}}},
        {"if":{"properties":{"op":{"const":"world_preview"}}},"then":{"required":["base_scene_id","edit"]}},
        {"if":{"properties":{"op":{"const":"world_delta"}}},"then":{"required":["base_scene_id"]}},
        {"if":{"properties":{"op":{"const":"surface_sources"}}},
         "then":{"required":["rep","parts","revision"],"additionalProperties":false,
            "properties":{"op":{},"rep":{},"parts":{},"revision":{}}}},
        {"if":{"properties":{"op":{"const":"source"}}},
         "then":{"required":["rep","part"],"description":"Inspect one part. For surfaces also pass a patch from describe. Use describe for part limits, locks, drivers and action tracks."}},
        {"if":{"properties":{"op":{"const":"action"}}},
         "then":{"required":["action"],"additionalProperties":false,
                 "properties":{"op":{},"action":{},"pattern":{},"upgrade":{"type":"boolean"},"transfer_options":{"type":["object","null"]}}}},
        {"if":{"properties":{"op":{"const":"trace"}}},
         "then":{"required":["rep","action","marker","times_ms"]}},
        {"if":{"properties":{"op":{"const":"render"}}},
         "then":{"additionalProperties":false,
                 "properties":{"op":{},"reps":{},"action":{},"times_ms":{"minItems":1,"description":"Strictly increasing milliseconds."},
                 "views_deg":{"items":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"number"},"description":"[yaw, pitch] in degrees."}},
                 "size":{},"detail":{},"particle_budget":{},"compare_part":{}}}},
        {"if":{"properties":{"op":{"const":"scene"}}},
         "then":{"additionalProperties":false,"properties":{"op":{},"inspection":{},"preview":{}}}},
        {"if":{"properties":{"op":{"const":"scene_render"}}},
         "then":{"required":["actor","camera","time_ms","size"],"additionalProperties":false,
                 "properties":{"op":{},"actor":{"description":"Actor ID from scene. This identifies the subject in a full cast render."},
                 "camera":{},"time_ms":{},"size":{},"detail":{},"particle_budget":{},"compare_part":{},"preview":{}}}},
        {"if":{"properties":{"op":{"const":"calibration_deviation"}}},
        "then":{"required":["rep","action"],"additionalProperties":false,
            "properties":{"op":{},"rep":{},"action":{},"time_ms":{},"point_budget":{},"fitting_mode":{},"bindings":{},"labels":{}}}}]);
    identity::extend_query(&mut schema);
    schema
}

fn point_selection() -> Value {
    json!({"type":"object","required":["revision","rep","part","patch","count","ranges"],"additionalProperties":false,
        "description":"Copy groups[].selection from probe_region for the same source revision, representation, part and patch.",
        "properties":{"revision":{"type":"string"},"rep":{"type":"string"},"part":{"type":"string"},"patch":{"type":"string"},
            "count":{"type":"integer","minimum":1},
            "ranges":{"type":"array","minItems":1,"description":"Sorted, disjoint inclusive [first,last] pairs of source point IDs.",
                "items":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"string"}}}}})
}

fn stroke_schema() -> Value {
    json!({"type":"object","required":["id","region","effect"],"description":"Select band (section, u, v), point (id), points (ids), or selection from probe_region. Apply paint with material, erase or restore.",
        "properties":{"region":{"type":"object","required":["kind"],"properties":{
            "kind":{"enum":["band","point","points","selection"]},"selection":point_selection()},
            "if":{"properties":{"kind":{"const":"selection"}}},"then":{"required":["selection"]}}}})
}

fn edit_operation() -> Value {
    let mut schema = json!({"type":"object","required":["op","part"],"properties":{
        "part":{"type":"string"},"op":{"enum":["paint_pixel","recolor_visible","shift_layer","animate","angle","insert_key","update_key","remove_key","move_patch","draw","add_patch","remove_patch","resample","add_point","refine_edge","collapse_edge","repair_gap","update_point","remove_point","sculpt","split","bind","set_joint","name_pose"]},
        "new_part":{"type":"string","default":"target","description":"For split, extract a connected seed region, exact ids or a probe selection from an explicit point patch in a single surface representation. A child keeps its point IDs. Supported backing becomes <new_part>_inferred on the parent."},
        "tolerance":{"type":"integer","minimum":0,"maximum":442,"description":"RGB distance from seed. Defaults to 32, or unrestricted when radius is given."},
        "pose":{"type":"string","description":"Pose name for this part and representation."},
        "key":{"type":"object","description":"A named layer pose or an independent joint key at ms."},
        "ms":{"type":"integer","minimum":0,"maximum":u32::MAX},
        "local":{"type":"boolean","default":false,"description":"Limit the edit to this representation. Required for surface transforms."},
        "binding":{"type":"object","description":"For bind use kind rigid, or kind blend with start and end in part coordinates from parent to child."},
        "patch":{"type":"string"},"point_id":{"type":"string"},"point":{"type":"object","required":["pos","normal","radius"]},
        "ids":{"type":"array","minItems":1,"items":{"type":"string"},"description":"Exact visible points for split. Omit seed, radius and tolerance."},
        "selection":point_selection(),
        "pivot":{"type":"array","items":{"type":"number"},"minItems":3,"maxItems":3,"description":"For split or set_joint, a rest pivot in the resulting parent's coordinates, or model coordinates for a root."},
        "seed":{"type":"string"},"radius":{"type":"number","exclusiveMinimum":0},
        "tool":{"type":"object","required":["kind"],"properties":{"kind":{"enum":["pull","slide","smooth","refine"]},
            "distance":{"type":"number"},"delta":{"type":"array"},"strength":{"type":"number","minimum":0,"maximum":1},"spacing":{"type":"number"},"prefix":{"type":"string"}}},
        "action":{"type":"string"},"beat":{"type":"integer","minimum":0},"canvas":{"type":"array"},"glyph":{"type":"string"},"from":{"type":"string","description":"Existing glyph to replace on the visible part only."},"color":{"type":"string","description":"Optionally define a fresh palette key when painting."},
        "delta_px":{"type":"array"},"degrees":{"type":"number"},"delta":{"type":"array"},"spacing":{"type":"number"},
        "beats_ms":{"type":"array"},"looped":{"type":"boolean"},"angles_deg":{"type":"array"},"keys":{"type":"array"},
        "source":{"type":"object","description":"New patch for add_patch."},
        "stroke":stroke_schema()
    }});
    let id = json!({"type":"string","minLength":1});
    let pair = |description: &str| {
        json!({"type":"array","minItems":2,"maxItems":2,"uniqueItems":true,"items":id,
            "description":description})
    };
    let parents = pair("For refine_edge or repair_gap, two distinct existing source point IDs on the same patch whose observed midpoint defines the inserted point.");
    let witnesses = pair("For repair_gap, two distinct existing source point IDs on the same patch enclosing the gap alongside parents.");
    let mut keep = id.clone();
    keep["description"] =
        json!("For collapse_edge, the surviving source point ID on the same patch.");
    let mut remove = id.clone();
    remove["description"] = json!(
        "For collapse_edge, the removed source point ID on the same patch, distinct from keep."
    );
    schema["properties"]["parents"] = parents.clone();
    schema["properties"]["witnesses"] = witnesses.clone();
    schema["properties"]["keep"] = keep.clone();
    schema["properties"]["remove"] = remove.clone();
    schema["properties"]["parent"] = json!({"type":["string","null"],"description":"For set_joint, reparent or detach with null. Omitting the pivot preserves its rest position."});
    schema["properties"]["pivot_point"] = json!({"type":"object","required":["part","patch","point_id"],"additionalProperties":false,
        "properties":{"part":{"type":"string"},"patch":{"type":"string"},"point_id":{"type":"string"}},
        "description":"For set_joint, use the rest center of a named source point as the pivot."});
    schema["properties"]["axis"] = json!({"type":"array","minItems":3,"maxItems":3,"items":{"type":"number"},"description":"For set_joint, a nonzero local rotation axis."});
    schema["properties"]["limits_deg"] = json!({"type":["array","null"],"minItems":2,"maxItems":2,"items":{"type":"number"},"description":"For set_joint, [min,max] must include zero and the action keys. Null clears limits."});
    schema["allOf"] = json!([
        {"if":{"properties":{"op":{"enum":["insert_key","update_key"]}}},
            "then":{"required":["action","key"],"oneOf":[
                {"properties":{"key":motion_key(false)}},
                {"required":["local"],"properties":{"local":{"const":true},"key":motion_key(true)}}
            ]}},
        {"if":{"properties":{"op":{"const":"remove_key"}}},"then":{"required":["action","ms"]}},
        {"if":{"properties":{"op":{"const":"split"}}},"then":{"required":["patch"],
            "oneOf":[{"required":["seed"]},{"required":["ids"]},{"required":["selection"]}],
            "if":{"anyOf":[{"required":["radius"]},{"required":["tolerance"]}]},"then":{"required":["seed"]}}},
        {"if":{"properties":{"op":{"enum":["add_point","update_point"]}}},"then":{"required":["patch","point_id","point"]}},
        {"if":{"properties":{"op":{"const":"refine_edge"}}},
            "then":{"required":["patch","point_id","parents"],"additionalProperties":false,
                "description":"Surface only. Insert a named point at the compiler-observed midpoint of two distinct existing points on the same patch without caller geometry.",
                "properties":{"op":{"const":"refine_edge"},"part":id,"patch":id,"point_id":id,"parents":parents}}},
        {"if":{"properties":{"op":{"const":"collapse_edge"}}},
            "then":{"required":["patch","keep","remove"],"additionalProperties":false,
                "description":"Surface only. Collapse two distinct existing points on the same patch by keeping keep and removing remove without caller geometry.",
                "properties":{"op":{"const":"collapse_edge"},"part":id,"patch":id,"keep":keep,"remove":remove}},
            "else":{"not":{"anyOf":[{"required":["keep"]},{"required":["remove"]}]}}},
        {"if":{"properties":{"op":{"const":"repair_gap"}}},
            "then":{"required":["patch","point_id","parents","witnesses"],"additionalProperties":false,
                "description":"Surface only. Insert a named point at the compiler-observed gap midpoint of two distinct existing parents enclosed by two distinct existing witnesses on the same patch without caller geometry.",
                "properties":{"op":{"const":"repair_gap"},"part":id,"patch":id,"point_id":id,"parents":parents,"witnesses":witnesses}},
            "else":{"not":{"required":["witnesses"]}}},
        {"if":{"required":["parents"]},
            "then":{"properties":{"op":{"enum":["refine_edge","repair_gap"]}}}},
        {"if":{"properties":{"op":{"const":"remove_point"}}},"then":{"required":["patch","point_id"]}},
        {"if":{"properties":{"op":{"const":"draw"}}},"then":{"required":["patch","stroke"]}},
        {"if":{"properties":{"op":{"const":"set_joint"}}},"then":{
            "description":"Rebase a rigid joint in a single surface representation. Preserve the resting artwork, children and anchors. Omitted fields stay unchanged.",
            "anyOf":[{"required":["parent"]},{"required":["pivot"]},{"required":["pivot_point"]},{"required":["axis"]},{"required":["limits_deg"]}],
            "not":{"required":["pivot","pivot_point"]}}}
    ]);
    identity::extend_edits(&mut schema);
    drawing::extend_edits(&mut schema);
    drivers::extend_edits(&mut schema);
    schema
}

fn split_input() -> Value {
    let xy =
        json!({"type":"array","minItems":2,"maxItems":2,"items":{"type":"integer","minimum":0}});
    let pivot = json!({"type":"array","minItems":2,"maxItems":2,"items":{"type":"number"}});
    json!({"type":"object","description":"Local files become a dots surface with layer0, layer1, etc. A seed or mask also runs the native particle split.", "oneOf":[
        {"required":["kind","image","seed"],"additionalProperties":false,"properties":{
            "kind":{"const":"image"},"image":{"type":"string"},"seed":xy,"pivot":pivot,
            "tolerance":{"type":"integer","minimum":0,"maximum":442,"description":"Connected particle RGB tolerance, default 32."}
        }},
        {"required":["kind","image","mask"],"additionalProperties":false,"properties":{
            "kind":{"const":"mask"},"image":{"type":"string"},"mask":{"type":"string"},
            "channel":{"enum":["luma","alpha"],"default":"luma"},"pivot":pivot
        }},
        {"required":["kind","parts"],"additionalProperties":false,"properties":{
            "kind":{"const":"segments"},
            "parts":{"type":"array","minItems":1,"description":"Named aligned planes in back-to-front order. Fill is unobserved artwork behind missing pixels.",
                "items":{"type":"object","required":["id","role","image"],"additionalProperties":false,
                    "properties":{"id":{"type":"string"},"role":{"type":"string"},"image":{"type":"string"},"parent":{"type":"string"},
                        "mask":{"type":"string"},"channel":{"enum":["luma","alpha"]},"pivot":pivot,"fill":{"type":"string"},
                        "tile_size":{"type":"integer","minimum":1,"maximum":65535}}}}
        }},
        {"required":["kind","layers"],"additionalProperties":false,"properties":{
            "kind":{"const":"layers"},"layers":{"type":"array","minItems":1,"items":{"type":"string"},"description":"Same-size RGBA files, back to front."},
            "max_edge":{"type":"integer","minimum":1,"maximum":65535,"description":"Optionally downsample the entire stack to this longest edge using nearest neighbors."}
        }}
    ]})
}

fn calibration_project_schema() -> Value {
    let pair = json!({"type":"array","minItems":2,"maxItems":2,"items":{"type":"number"}});
    let image = json!({"type":"object","required":["content_id","license_scope","natural_size","crop_rect"],"additionalProperties":false,
        "description":"Project-local image metadata. Use a relative path_hint and a content ID of the original bytes.",
        "properties":{"content_id":{"type":"string","pattern":"^[a-fA-F0-9]{16}$"},"path_hint":{"type":["string","null"]},
            "license_scope":{"type":"string"},"natural_size":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"integer","minimum":1}},
            "crop_rect":{"type":"array","minItems":4,"maxItems":4,"items":{"type":"integer","minimum":0}}}});
    let view = json!({"type":"object","required":["view_id","role","yaw_deg","time_ms","camera","render"],"additionalProperties":false,
        "properties":{"view_id":{"type":"string"},"role":{"enum":["fit","holdout"]},"yaw_deg":{"type":"number"},"time_ms":{"type":"integer","minimum":0},
        "camera":{"type":"object","required":["target","yaw_deg","pitch_deg","ortho_height","size"],"properties":{
            "target":{"type":"array","minItems":3,"maxItems":3,"items":{"type":"number"}},"yaw_deg":{"type":"number"},
            "pitch_deg":{"type":"number","minimum":-90,"maximum":90},"ortho_height":{"type":"number","exclusiveMinimum":0},
            "size":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"integer","minimum":1}},"parallax":{"const":0},"pixel_snap":{"type":"boolean"}}},
        "render":{"type":"object","required":["lighting","shading","outline","detail","lod_bias","particle_budget"],
            "properties":{"lighting":{"type":"string"},"shading":{"type":"string"},"outline":{"type":"boolean"},"detail":{"type":"string"},
            "lod_bias":{"type":"number","exclusiveMinimum":0},"particle_budget":{"type":"integer","minimum":1}}},
        "reference":image,"locked":{"type":"boolean"},
        "locked_transform":{"type":"object","required":["tx","ty","rotation_rad","scale"]},
        "anchors":{"type":"array","items":{"type":"object","required":["id","role","image_px","canvas_px"],
            "properties":{"id":{"type":"string"},"role":{"enum":["fit","validation"]},"image_px":pair,"canvas_px":pair,"visible":{"type":"boolean"}}}}
    }});
    json!({"type":"object","required":["schema_version","entity_id","entity_revision","views"],"additionalProperties":false,
        "properties":{"schema_version":{"const":1},"entity_id":{"type":"string"},"entity_revision":{"type":"string"},
        "views":{"type":"object","additionalProperties":view}}})
}

fn calibration_proposal_schema() -> Value {
    let names = json!({"type":"array","minItems":1,"items":{"type":"string","minLength":1}});
    let driver = drivers::driver(drivers::Route::Calibration);
    let morph = drivers::morph_target();
    let allowed = [
        "angle",
        "shift_layer",
        "insert_key",
        "update_key",
        "remove_key",
        "upsert_driver",
        "upsert_morph_target",
    ];
    let operation = json!({"type":"object","required":["op","part"],"additionalProperties":false,"properties":{
    "op":{"enum":allowed},"part":{"type":"string"},"action":{"type":"string"},"beat":{"type":"integer","minimum":0},
    "degrees":{"type":"number"},"delta_px":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"number"}},
    "driver_id":{"type":"string"},"name":{"type":"string"},"local":{"type":"boolean"},"ms":{"type":"integer","minimum":0},
    "key":{"oneOf":[motion_key(false),motion_key(true)]},"spec":{"type":"object"}},
    "oneOf":[
        {"properties":{"op":{"const":"angle"}},"required":["action","beat","degrees"]},
        {"properties":{"op":{"const":"shift_layer"}},"required":["action","beat","delta_px"]},
        {"properties":{"op":{"enum":["insert_key","update_key"]}},"required":["action","key"]},
        {"properties":{"op":{"const":"remove_key"}},"required":["action","ms"]},
        {"properties":{"op":{"const":"upsert_driver"},"spec":driver},"required":["driver_id","spec"]},
        {"properties":{"op":{"const":"upsert_morph_target"},"spec":morph},"required":["name","spec"]}
    ]});
    json!({"type":"object","additionalProperties":false,
    "description":"Use the two revisions from history. A proposal only stages a draft. A final comparison needs complete matching baseline and candidate reports under a new operation ID.",
    "required":["base_revision","calibration_revision","allowed_reps","allowed_parts","allowed_ops","reason","expected_improvement","max_budget","mutations"],
    "properties":{"base_revision":{"type":"string"},"calibration_revision":{"type":"string"},"allowed_reps":names,"allowed_parts":names,
        "allowed_ops":{"type":"array","minItems":1,"items":{"enum":allowed}},
        "reason":{"type":"string","minLength":1},"expected_improvement":{"type":"string","minLength":1},
        "max_budget":{"type":"integer","minimum":1,"maximum":u16::MAX,"description":"Total edits across all mutations."},
        "mutations":{"type":"array","minItems":1,"items":{"type":"object","required":["rep","ops"],"additionalProperties":false,
            "properties":{"rep":{"type":"string"},"ops":{"type":"array","minItems":1,"items":operation}}}},
        "ai_audit":{"type":"object","additionalProperties":false,"required":["model","input_revision","duration_ms","calls","retries"],
            "description":"Omit for a local proposal. Input revision must match the base. Include retries in the total calls.",
            "properties":{"model":{"type":"string","minLength":1},"input_revision":{"type":"string"},"duration_ms":{"type":"integer","minimum":0},
                "calls":{"type":"integer","minimum":1},"retries":{"type":"integer","minimum":0}}}
    }})
}

fn review_schema() -> Value {
    json!({
        "type":"object", "additionalProperties":false,
        "description":"Query op=render on the project with top-level draft set to the operation ID. Omit reps to cover every representation. Check revision against candidate_revision and inspect the images. An authorized reviewer may return the complete review object with only reviewer filled in. Keep the draft pending without approval. Calibrated proposals also require calibration evidence and human CLI acceptance.",
        "required":["reviewer","images"],
        "properties":{
            "reviewer":{"type":"string","minLength":1,"description":"Identity of the actual reviewer."},
            "calibration_revision":{"type":"string"},
            "images":{"type":"object","minProperties":1,
                "description":"Map from representation IDs to the complete original render proofs. New reviews require playback capture. Live screenshots, scene previews and a list of IDs cannot substitute for proof.",
                "additionalProperties":{"type":"array","minItems":1,"items":{
                    "type":"object","additionalProperties":false,
                    "required":["artifact","path","image_id","capture"],
                    "properties":{"artifact":{"type":"string"},"path":{"type":"string"},
                        "image_id":{"type":"string"},"capture":{"type":"object"}}
                }}
            }
        }
    })
}

pub(crate) fn edit_schema() -> Value {
    let mut schema = json!({"type":"object","required":["mode"],"properties":{
        "mode":{"enum":["create","drawing","split","adopt","trial","shape_trial","repair","accept","approve","discard","restore","compose","world_trial","world_identity_trial","world_accept","world_discard","world_restore","world_compact","save_calibration","relink_calibration","propose_calibration"]},
        "entity_id":{"type":"string","description":"Required with input in mode split or identity_import. Use a new directory."},
        "license":{"type":"string"},"input":split_input(),
        "directory":{"type":"string","description":"Source-only or plain export directory under the library to adopt at revision."},
        "output":{"type":"string","description":"New scene or adopted project directory under the library."},
        "cast":{"type":"object","required":["id","assets","actors"],"properties":{"environment":staging::environment(),"acceptance":inspection_schema()},"description":"Named assets use directory, rep, optional revision and require_approved. Optional cameras are orthographic presets. Actors reference an asset. Set sync_group to an exact name other than * for linked seeks. phase_ms adds a nonnegative offset up to the clip duration. Equipment maps sockets to option IDs or null. Missing sockets inherit defaults."},
        "perform":{"type":"object","required":["selection","action"],"properties":{"selection":selection_schema(),"action":{"type":"string"}}},"operation_id":{"type":"string"},"base_revision":{"type":"string"},
        "candidate_revision":{"type":"string"},"revision":{"type":"string"},"source":live_source_schema(),"policy":policy_schema(),"add_goals":policy_schema(),
        "budget":{"type":"integer","minimum":0,"maximum":65535},"review":review_schema(),
        "changes":{"type":"array","minItems":1,"items":{"type":"object","additionalProperties":false,"required":["rep","ops"],"properties":{
            "rep":{"type":"string"},"ops":{"type":"array","minItems":1,"items":edit_operation()}
        }}}
    }});
    let project = calibration_project_schema();
    let deviation = json!({"type":"object","description":"Use the full calibration_deviation query result for this revision, including fit and holdout views.",
        "required":["calibration_revision","entity_revision","rep","action","time_ms","fitting_mode","point_budget","views"],
        "properties":{"calibration_revision":{"type":"string"},"entity_revision":{"type":"string"},"rep":{"type":"string"},"action":{"type":"string"},
            "time_ms":{"type":"integer","minimum":0},"fitting_mode":{"const":false},"point_budget":{"type":"integer","minimum":1},
            "views":{"type":"array","items":{"type":"object","required":["view_id","role","anchor_errors","occlusion_checks","unknown_items"]}}}});
    let props = &mut schema["properties"];
    let site = json!({"type":"object","required":["actor","uses"],"additionalProperties":false,
        "properties":{"actor":{"type":"string"},"uses":{"type":"array","items":{"type":"string","minLength":1},"minItems":1,"uniqueItems":true},
            "marker":{"type":"object","required":["part"],"description":"Part pivot, named anchor or particle. Omit to use the actor root."},
            "occupied_by":{"type":"string","description":"Initial occupant actor ID at compose only."}}});
    props["cast"]["properties"]["sites"] = json!({"type":"object","additionalProperties":site});
    props["site_edits"] = json!({"type":"object","description":"world_trial edits by stable site ID. Place or replace a free site. Only its occupant can release it.",
    "additionalProperties":{"oneOf":[
        {"type":"object","required":["op","site"],"additionalProperties":false,
            "properties":{"op":{"const":"place"},"site":{"allOf":[site,{"not":{"required":["occupied_by"]}}]}}},
        {"type":"object","required":["op","actor"],"additionalProperties":false,
            "properties":{"op":{"enum":["claim","release"]},"actor":{"type":"string"}}},
        {"type":"object","required":["op"],"additionalProperties":false,"properties":{"op":{"const":"remove"}}}
    ]}});
    props["scene"] = json!({"type":"string","description":"For world_* operations use the library root as path. Supply the relative scene directory and base_revision from world_history."});
    props["actors"] = json!({"type":"object","description":"world_trial upserts complete instance records by ID. Omitted instances remain pinned."});
    props["assets"] = json!({"type":"object","description":"world_trial upserts complete asset references with explicit revision."});
    props["asset_edits"] = json!({"type":"object","minProperties":1,"additionalProperties":props["changes"],
        "description":"world_trial only. Supply operation_id and map retained aliases to guarded mutations. Complete any required reviews and repeat the same request. Accept or discard the resulting world candidate as one unit."});
    props["interactions"] =
        props["cast"]["properties"]["environment"]["properties"]["interactions"].clone();
    props["remove_actors"] = json!({"type":"array","items":{"type":"string"},"uniqueItems":true});
    props["max_vxc_bytes"] = json!({"type":"integer","minimum":0,"description":"Optional output size warning for split or identity_import."});
    props["view_id"] = json!({"type":"string"});
    props["image"] =
        project["properties"]["views"]["additionalProperties"]["properties"]["reference"].clone();
    props["project"] = project;
    props["spec"] = calibration_proposal_schema();
    props["base_deviation"] = deviation.clone();
    props["candidate_deviation"] = deviation;
    props["tasks"] = json!({"type":"array","minItems":1,
    "description":"Expand geometry against base_revision, without sending particle arrays. Use the shape_math guide for inputs.",
    "items":{"type":"object","required":["kind","input"],"additionalProperties":false,
        "properties":{"kind":{"enum":voxlet_authoring::shape_math::EDIT_KINDS},"input":{"type":"object"},"attach":{"type":"object"}},
        "if":{"properties":{"kind":{"const":"loft"}}},"then":{"required":["attach"]},"else":{"not":{"required":["attach"]}},
        "allOf":[
            {"if":{"properties":{"kind":{"const":"form"}}},"then":{"properties":{"input":{"required":["stations","target"]}}}},
            {"if":{"properties":{"kind":{"const":"warp"}}},"then":{"properties":{"input":{"required":["drawing"]}}}},
            {"if":{"properties":{"kind":{"const":"deform"}}},"then":{"properties":{"input":{"required":["name"]}}}}
        ]}});
    schema["allOf"] = json!([
        {"if":{"properties":{"mode":{"const":"drawing"}}},"then":drawing::request()},
        {"if":{"properties":{"mode":{"enum":["world_trial","world_identity_trial","world_accept","world_discard","world_restore","world_compact"]}}},
            "then":{"required":["scene","base_revision"]}},
        {"if":{"required":["site_edits"]},"then":{"properties":{"mode":{"const":"world_trial"}}}},
        {"if":{"required":["asset_edits"]},"then":{"required":["operation_id"],"properties":{"mode":{"const":"world_trial"}}}},
        {"if":{"properties":{"mode":{"enum":["world_accept","world_discard"]}}},
            "then":{"required":["candidate_revision"]}},
        {"if":{"properties":{"mode":{"const":"world_restore"}}},
            "then":{"required":["revision"]}},
        {"if":{"properties":{"mode":{"const":"shape_trial"}}},
            "then":{"required":["operation_id","base_revision","tasks"],"additionalProperties":false,
                "properties":{"mode":{},"operation_id":{},"base_revision":{},"tasks":{},"add_goals":{}}},
            "else":{"not":{"required":["tasks"]}}},
        {"if":{"properties":{"mode":{"const":"trial"}}},
            "then":{"required":["operation_id","base_revision","changes"],"additionalProperties":false,
                "properties":{"mode":{},"operation_id":{},"base_revision":{},"changes":{},"add_goals":{}},
                "description":"Use a fresh operation_id and history.active_revision as base_revision. Check history.capabilities and describe before editing. Trial changes stay in the draft until acceptance."}},
        {"if":{"properties":{"mode":{"const":"save_calibration"}}},
            "then":{"required":["operation_id","base_revision","project"],"additionalProperties":false,
                "properties":{"mode":{},"operation_id":{},"base_revision":{},"project":{}}}},
        {"if":{"properties":{"mode":{"const":"relink_calibration"}}},
            "then":{"required":["operation_id","base_revision","view_id","image"],"additionalProperties":false,
                "properties":{"mode":{},"operation_id":{},"base_revision":{},"view_id":{},"image":{}}}},
        {"if":{"properties":{"mode":{"const":"propose_calibration"}}},
            "then":{"required":["operation_id","base_revision","spec"],"additionalProperties":false,
                "properties":{"mode":{},"operation_id":{},"base_revision":{},"spec":{},"base_deviation":{},"candidate_deviation":{}}}}
    ]);
    identity::extend_edit_modes(&mut schema);
    schema
}

#[test]
fn batch_source_query_requires_distinct_nodes_and_a_revision() {
    let schema = query_schema();
    let ops = &schema["properties"]["op"]["enum"];
    assert!(ops.as_array().unwrap().contains(&json!("surface_sources")));
    let parts = &schema["properties"]["parts"];
    assert_eq!(parts["minItems"], 1);
    assert_eq!(parts["uniqueItems"], true);
    let clause = schema["allOf"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["if"]["properties"]["op"]["const"] == "surface_sources")
        .unwrap();
    assert_eq!(
        clause["then"]["required"],
        json!(["rep", "parts", "revision"])
    );
}

#[test]
fn refine_edge_edit_op_requires_distinct_parents_without_geometry() {
    let edit = edit_schema();
    assert!(!edit["properties"]["mode"]["enum"]
        .as_array()
        .unwrap()
        .contains(&json!("refine_edge")));
    let op = &edit["properties"]["changes"]["items"]["properties"]["ops"]["items"];
    let ops = op["properties"]["op"]["enum"].as_array().unwrap();
    let add_idx = ops.iter().position(|v| v == "add_point").unwrap();
    assert_eq!(ops[add_idx + 1], json!("refine_edge"));
    let parents = &op["properties"]["parents"];
    assert_eq!(parents["type"], "array");
    assert_eq!(parents["minItems"], 2);
    assert_eq!(parents["maxItems"], 2);
    assert_eq!(parents["uniqueItems"], true);
    assert_eq!(parents["items"], json!({"type":"string","minLength":1}));
    let clause = op["allOf"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["if"]["properties"]["op"]["const"] == "refine_edge")
        .unwrap();
    assert_eq!(
        clause["then"]["required"],
        json!(["patch", "point_id", "parents"])
    );
    assert_eq!(clause["then"]["additionalProperties"], false);
    let allowed = clause["then"]["properties"].as_object().unwrap();
    assert_eq!(allowed.len(), 5);
    for key in ["op", "part", "patch", "point_id", "parents"] {
        assert!(allowed.contains_key(key), "missing {key}");
    }
    assert!(!allowed.contains_key("point"));
    assert_eq!(clause["then"]["properties"]["parents"], *parents);
    assert!(clause.get("else").is_none());
    let parents_clause = op["allOf"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["if"]["required"] == json!(["parents"]))
        .unwrap();
    assert_eq!(
        parents_clause["then"],
        json!({"properties":{"op":{"enum":["refine_edge","repair_gap"]}}})
    );
}

#[test]
fn collapse_edge_and_repair_gap_edit_ops_are_strict_without_geometry() {
    let edit = edit_schema();
    let modes = edit["properties"]["mode"]["enum"].as_array().unwrap();
    assert!(!modes.contains(&json!("collapse_edge")));
    assert!(!modes.contains(&json!("repair_gap")));

    let op = &edit["properties"]["changes"]["items"]["properties"]["ops"]["items"];
    let ops = op["properties"]["op"]["enum"].as_array().unwrap();
    let refine_idx = ops.iter().position(|v| v == "refine_edge").unwrap();
    assert_eq!(ops[refine_idx + 1], json!("collapse_edge"));
    assert_eq!(ops[refine_idx + 2], json!("repair_gap"));

    let id = json!({"type":"string","minLength":1});
    let keep = &op["properties"]["keep"];
    let remove = &op["properties"]["remove"];
    for field in [keep, remove] {
        assert_eq!(field["type"], "string");
        assert_eq!(field["minLength"], 1);
    }

    let parents = &op["properties"]["parents"];
    let witnesses = &op["properties"]["witnesses"];
    assert_eq!(witnesses["type"], "array");
    assert_eq!(witnesses["minItems"], 2);
    assert_eq!(witnesses["maxItems"], 2);
    assert_eq!(witnesses["uniqueItems"], true);
    assert_eq!(witnesses["items"], id);

    let all_of = op["allOf"].as_array().unwrap();
    let collapse = all_of
        .iter()
        .find(|c| c["if"]["properties"]["op"]["const"] == "collapse_edge")
        .unwrap();
    assert_eq!(
        collapse["then"]["required"],
        json!(["patch", "keep", "remove"])
    );
    assert_eq!(collapse["then"]["additionalProperties"], false);
    let collapse_props = collapse["then"]["properties"].as_object().unwrap();
    assert_eq!(collapse_props.len(), 5);
    for key in ["op", "part", "patch", "keep", "remove"] {
        assert!(collapse_props.contains_key(key), "missing {key}");
    }
    assert!(!collapse_props.contains_key("point"));
    assert!(!collapse_props.contains_key("point_id"));
    assert!(!collapse_props.contains_key("parents"));
    assert!(!collapse_props.contains_key("witnesses"));
    assert_eq!(collapse_props["part"], id);
    assert_eq!(collapse_props["patch"], id);
    assert_eq!(collapse_props["keep"], *keep);
    assert_eq!(collapse_props["remove"], *remove);
    assert_eq!(
        collapse["else"],
        json!({"not":{"anyOf":[{"required":["keep"]},{"required":["remove"]}]}})
    );

    let repair = all_of
        .iter()
        .find(|c| c["if"]["properties"]["op"]["const"] == "repair_gap")
        .unwrap();
    assert_eq!(
        repair["then"]["required"],
        json!(["patch", "point_id", "parents", "witnesses"])
    );
    assert_eq!(repair["then"]["additionalProperties"], false);
    let repair_props = repair["then"]["properties"].as_object().unwrap();
    assert_eq!(repair_props.len(), 6);
    for key in ["op", "part", "patch", "point_id", "parents", "witnesses"] {
        assert!(repair_props.contains_key(key), "missing {key}");
    }
    assert!(!repair_props.contains_key("point"));
    assert!(!repair_props.contains_key("keep"));
    assert!(!repair_props.contains_key("remove"));
    assert_eq!(repair_props["part"], id);
    assert_eq!(repair_props["patch"], id);
    assert_eq!(repair_props["point_id"], id);
    assert_eq!(repair_props["parents"], *parents);
    assert_eq!(repair_props["witnesses"], *witnesses);
    assert_eq!(repair["else"], json!({"not":{"required":["witnesses"]}}));
}

#[test]
fn typed_examples_are_executable() {
    let doc: voxlet_compiler::entity::Document = serde_json::from_value(source_example()).unwrap();
    let query: voxlet_authoring::query::Query = serde_json::from_value((QUERY.example)()).unwrap();
    query.run(&doc, &Default::default()).unwrap();
    doc.encode("solid").unwrap();
    let timed: voxlet_compiler::entity::Document =
        serde_json::from_value(timed_source_example()).unwrap();
    timed.encode("solid").unwrap();
    let live: voxlet_compiler::entity::Document =
        serde_json::from_value(live_source_example()).unwrap();
    live.encode("front").unwrap();
    let inspect = |request| {
        let query: voxlet_authoring::query::Query = serde_json::from_value(request).unwrap();
        query.run(&live, &Default::default()).unwrap()["evidence"].clone()
    };
    let info = inspect(json!({"op":"describe"}));
    assert_eq!(info["parts"]["tip"]["driven_by"], json!(["swing"]));
    assert_eq!(
        info["representations"]["front"]["sources"]["tip"]["frames"],
        json!(["b"])
    );
    let source = inspect(json!({"op":"source","rep":"front","part":"tip","frame":0}));
    assert_eq!(source["source"]["tiles"]["b"]["origin"], json!([3, 4]));
    let trace = inspect(json!({"op":"trace","rep":"front","action":"swing",
        "marker":{"part":"tip","anchor":"end"},"times_ms":[0,75,150]}));
    let samples = &trace["samples"];
    assert_ne!(
        samples[0]["location"]["position"],
        samples[1]["location"]["position"]
    );
    assert_eq!(samples[2]["source_keys"], json!(["tip"]));
    assert_eq!(
        live_source_schema()["properties"]["schema_version"]["const"],
        5
    );
    assert_eq!(
        doc.dependency("front").unwrap(),
        timed.dependency("front").unwrap()
    );
    let _: voxlet_authoring::repository::Command =
        serde_json::from_value((EDIT.example)()).unwrap();
}
