//! Shared v4 wire shapes. Ordinary trials and guarded calibration have distinct
//! operation lists and target permissions.
use serde_json::{json, Value};

fn vector(len: usize) -> Value {
    json!({"type":"array","minItems":len,"maxItems":len,"items":{"type":"number"}})
}

fn param() -> Value {
    json!({"type":"object","additionalProperties":false,"required":["kind","default_value","min","max"],
    "description":"Use numeric values even for bool and discrete. Keep min <= default_value <= max.",
    "properties":{
        "kind":{"enum":["scalar","bool","discrete"]},"unit":{"type":"string","default":""},
        "default_value":{"type":"number"},"min":{"type":"number"},"max":{"type":"number"},
        "allow_host":{"type":"boolean","default":true},"allow_action":{"type":"boolean","default":true}
    }})
}

fn driver_input() -> Value {
    json!({"oneOf":[
        {"type":"object","additionalProperties":false,"required":["kind","param"],
            "properties":{"kind":{"const":"param"},"param":{"type":"string","description":"An existing parameter name."}}},
        {"type":"object","additionalProperties":false,"required":["kind","reference_bone","front_axis","right_axis"],
            "description":"Use view_relative with two nonparallel axes. Never rotate or transform the reference bone or its ancestors.",
            "properties":{"kind":{"const":"view_azimuth_deg"},"reference_bone":{"type":"string"},
                "front_axis":vector(3),"right_axis":vector(3),"zero_offset_deg":{"type":"number","default":0},
                "transition_deg":{"type":"number","minimum":0,"default":15}}}
    ]})
}

// Keep the type of each output sample tied to the target that consumes it.
fn channel(kind: &str, extra: Value, value: Value) -> Value {
    let mut target = json!({"type":"object","additionalProperties":false,"required":["kind","part"],
        "properties":{"kind":{"const":kind},"part":{"type":"string"}}});
    for (field, schema) in extra.as_object().unwrap() {
        target["required"]
            .as_array_mut()
            .unwrap()
            .push(json!(field));
        target["properties"][field] = schema.clone();
    }
    json!({"properties":{"target":target,"samples":{"type":"array","minItems":1,
        "description":"Use strictly increasing input values.",
        "items":{"type":"object","required":["input","value"],"additionalProperties":false,
            "properties":{"input":{"type":"number"},"value":value}}}}})
}

#[derive(Clone, Copy)]
pub(super) enum Route {
    Trial,
    Calibration,
}

pub(super) fn driver(route: Route) -> Value {
    let mut axis = vector(3);
    axis["description"] = json!("Nonzero local axis. Scalar samples add a rotation in degrees.");
    let mut trs = super::motion_key(true);
    trs["properties"].as_object_mut().unwrap().remove("ms");
    trs["properties"]["kind"] = json!({"const":"trs"});
    trs["required"] = json!(["kind", "translation", "rotation_quat", "scale"]);
    trs["description"] = json!("Use a unit XYZW quaternion and positive scales.");
    let mut channels = vec![
        channel(
            "bone_angle",
            json!({"axis":axis}),
            json!({"type":"object","additionalProperties":false,
            "required":["kind","value"],"properties":{"kind":{"const":"scalar"},"value":{"type":"number"}}}),
        ),
        channel("bone_trs", json!({}), trs),
        channel(
            "morph_weight",
            json!({"target":{"type":"string","description":"A morph on the target part."}}),
            json!({"type":"object","additionalProperties":false,"required":["kind","value"],
                "properties":{"kind":{"const":"scalar"},"value":{"type":"number","minimum":0,"maximum":1}}}),
        ),
    ];
    let mut required = vec!["scope", "input", "target", "samples"];
    let rep = match route {
        Route::Calibration => {
            required.push("rep");
            json!({"type":"string","description":"Match the mutation representation and preserve any existing driver target."})
        }
        Route::Trial => {
            channels.push(channel("part_visibility",json!({}),json!({"type":"object","additionalProperties":false,
                "required":["kind","value"],"properties":{"kind":{"const":"bool"},"value":{"type":"boolean"}}})));
            channels.push(channel("part_material",json!({}),json!({"type":"object","additionalProperties":false,
                "required":["kind","index"],"properties":{"kind":{"const":"material_index"},
                    "index":{"type":"integer","minimum":0,"maximum":u16::MAX,"description":"Zero-based index in the surface material_ids list."}}})));
            json!({"type":["string","null"],"description":"Name the surface to constrain the driver. Omitted or null is shared."})
        }
    };
    let combine = json!({"description":"A channel has one exclusive writer by default. Additive writers need distinct orders and an ordered clamp if present.",
    "oneOf":[
        {"type":"object","additionalProperties":false,"required":["kind"],"properties":{"kind":{"const":"exclusive"}}},
        {"type":"object","additionalProperties":false,"required":["kind","order"],"properties":{
            "kind":{"const":"additive"},"order":{"type":"integer","minimum":0,"maximum":u32::MAX},
            "clamp":{"type":["array","null"],"minItems":2,"maxItems":2,"items":{"type":"number"}}}}
    ]});
    json!({"type":"object","required":required,"additionalProperties":false,
        "properties":{"scope":{"enum":["actor_pose","actor_shared","view_relative"]},"rep":rep,
            "input":driver_input(),"target":{"type":"object"},"samples":{"type":"array"},"combine":combine},
        "if":{"properties":{"input":{"properties":{"kind":{"const":"view_azimuth_deg"}}}}},
        "then":{"properties":{"scope":{"const":"view_relative"}}},
        "oneOf":channels})
}

pub(super) fn morph_target() -> Value {
    let address = json!({"oneOf":[
        {"type":"object","additionalProperties":false,"required":["kind","patch","point_id"],
            "properties":{"kind":{"const":"named"},"patch":{"type":"string"},"point_id":{"type":"string"}}},
        {"type":"object","additionalProperties":false,"required":["kind","patch","section","uv"],
            "properties":{"kind":{"const":"generated"},"patch":{"type":"string"},
                "section":{"type":"integer","minimum":0,"maximum":u32::MAX},"uv":vector(2)}}
    ]});
    json!({"type":"object","required":["base_geometry_revision","part","deltas"],"additionalProperties":false,
        "description":"Use distinct stable source addresses from the selected surface. Never use compiled point indices.",
        "properties":{"base_geometry_revision":{"type":"string","minLength":1},"part":{"type":"string"},
            "deltas":{"type":"array","minItems":1,"items":{"type":"object","required":["address","pos_delta"],"additionalProperties":false,
                "properties":{"address":address,"pos_delta":vector(3),"normal_delta":vector(3),"radius_delta":{"type":"number"}}}},
            "critical_points":{"type":"array","items":address}}})
}

fn keys(field: &str, value: Value) -> Value {
    json!({"type":"array","description":"Use strictly increasing times within the action duration.",
        "items":{"type":"object","additionalProperties":false,"required":["ms",field],
            "properties":{"ms":{"type":"integer","minimum":0,"maximum":u32::MAX},(field):value}}})
}

fn appearance_track() -> Value {
    json!({"type":"object","additionalProperties":false,"properties":{
        "visibility":keys("visible",json!({"type":"boolean"})),
        "material":keys("material_id",json!({"type":"string","description":"An existing ID in the surface material_ids list."}))
    }})
}

pub(super) fn extend_source(schema: &mut Value) {
    let props = &mut schema["properties"];
    props["params"] = json!({"type":"object","additionalProperties":param()});
    props["drivers"] = json!({"type":"object","additionalProperties":driver(Route::Trial)});
    props["direction_variants"] = json!({"type":"object","additionalProperties":{"type":"object","additionalProperties":false,
        "required":["sectors","variants"],"properties":{"sectors":{"type":"integer","minimum":1,"maximum":u8::MAX},
        "variants":{"type":"object","minProperties":1,"additionalProperties":{"type":"string"},
            "description":"Map sector numbers below sectors to existing action names."}}}});
    let surface = &mut props["representations"]["additionalProperties"]["oneOf"][1]["properties"];
    surface["morph_targets"] = json!({"type":"object","additionalProperties":morph_target()});
    let unit = json!({"type":"number","minimum":0,"maximum":1});
    surface["materials"] = json!({"type":"object","additionalProperties":{"type":"object","required":["rgb"],
        "additionalProperties":false,"properties":{
            "rgb":{"type":"array","minItems":3,"maxItems":3,"items":{"type":"integer","minimum":0,"maximum":255}},
            "metallic":unit,"roughness":unit,"emissive":unit}}});
    let action = &mut props["actions"]["additionalProperties"]["properties"];
    let mut scalar = keys("value", json!({"type":"number"}));
    scalar["minItems"] = json!(1);
    action["param_tracks"] = json!({"type":"object","additionalProperties":scalar,
        "description":"Use parameters with allow_action and values within their declared ranges."});
    scalar["items"]["properties"]["value"] = unit;
    action["morph_tracks"] = json!({"type":"object","additionalProperties":{"type":"object","additionalProperties":scalar},
        "description":"Surface representation, then morph name."});
    action["appearance_tracks"] = json!({"type":"object","additionalProperties":{"type":"object","additionalProperties":appearance_track()},
        "description":"Surface representation, then part."});
}

fn parameter_example() -> Value {
    json!({"op":"upsert_param","part":"bar","name":"deflection",
        "spec":{"kind":"scalar","unit":"ratio","default_value":0,"min":0,"max":1}})
}

fn driver_example() -> Value {
    json!({"op":"upsert_driver","part":"bar","driver_id":"deflect_bar","spec":{
        "scope":"actor_pose","rep":"solid","input":{"kind":"param","param":"deflection"},
        "target":{"kind":"bone_angle","part":"bar","axis":[0,1,0]},
        "samples":[{"input":0,"value":{"kind":"scalar","value":0}},
                   {"input":1,"value":{"kind":"scalar","value":30}}]}})
}

pub(super) fn source_example() -> Value {
    let mut doc = super::timed_source_example();
    doc["schema_version"] = json!(4);
    doc["params"]["deflection"] = parameter_example()["spec"].clone();
    doc["drivers"]["deflect_bar"] = driver_example()["spec"].clone();
    // At the middle beat, clearing a host override differs from setting zero.
    doc["actions"]["swing"]["param_tracks"]["deflection"] = json!([
        {"ms":0,"value":0},{"ms":150,"value":0.25},{"ms":300,"value":0}
    ]);
    doc["representations"]["solid"]["nodes"]["bar"]["patches"]["mark"] = json!({
        "material":{"rgb":[255,255,255]},"shape":{"kind":"points","points":{
            "tip":{"pos":[0,0,-3.6],"normal":[0,0,-1],"radius":0.2}
        }}
    });
    doc
}

// Register only the public operations. In particular, the compiler's internal
// action provenance update must never be inferred from the Change enum.
pub(super) fn extend_edits(schema: &mut Value) {
    let properties = &mut schema["properties"];
    properties["name"] = json!({"type":"string","description":"Parameter or morph target name."});
    properties["driver_id"] = json!({"type":"string","description":"Document-wide driver ID."});
    properties["spec"] = json!({"type":"object"});
    properties["track"] = json!({"type":["object","null"]});
    let mut publish = |example: Value, fields: Value, description: &str| {
        let op = &example["op"];
        schema["properties"]["op"]["enum"]
            .as_array_mut()
            .unwrap()
            .push(op.clone());
        let mut required = vec!["op", "part"];
        let mut properties = json!({"op":{"const":op},"part":{"type":"string"}});
        for (field, shape) in fields.as_object().unwrap() {
            required.push(field);
            properties[field] = shape.clone();
        }
        schema["allOf"].as_array_mut().unwrap().push(json!({
            "if":{"properties":{"op":{"const":op}}},
            "then":{"description":description,"required":required,"additionalProperties":false,
                "properties":properties,"examples":[example]}
        }));
    };
    let id = json!({"type":"string","minLength":1});
    publish(parameter_example(),json!({"name":id,"spec":param()}),
        "Trial a document-wide parameter. Requires unlocked motion on the edit part and all consumers when changed. Promotes the draft to v4. Try this with the driver example on entity-v2 or entity-v3.");
    publish(driver_example(),json!({"driver_id":id,"spec":driver(Route::Trial)}),
        "Trial a driver on an unlocked motion target. Match target.part to part and any explicit spec.rep to changes.rep. Keep the original part and representation scope on replacement. Surface playback only. Promotes the draft to v4.");
    publish(json!({"op":"remove_driver","part":"bar","driver_id":"deflect_bar"}),json!({"driver_id":id}),
        "Remove an existing v4 driver on its original part and representation. Requires unlocked motion. Its parameter remains declared.");
    publish(json!({"op":"upsert_morph_target","part":"bar","name":"bend_tip","spec":{
        "part":"bar","base_geometry_revision":"replace_with_current_revision",
        "deltas":[{"address":{"kind":"named","patch":"mark","point_id":"tip"},"pos_delta":[0.1,0,0]}]}}),
        json!({"name":id,"spec":morph_target()}),
        "Surface only. Requires unlocked shape. Match spec.part to part and base_geometry_revision to the trial base_revision. Keep the original part on replacement. Promotes the draft to v4. The example uses the named tip point in entity-v4.");
    publish(json!({"op":"remove_morph_target","part":"bar","name":"bend_tip"}),json!({"name":id}),
        "Remove an existing v4 surface morph on its original part. Requires unlocked shape. Resolve dependent drivers and action tracks first.");
    publish(json!({"op":"set_appearance_track","part":"bar","action":"swing",
        "track":{"visibility":[{"ms":0,"visible":true},{"ms":150,"visible":false}]}}),
        json!({"action":id,"track":appearance_track()}),
        "Surface only. Requires unlocked motion and an existing action. Replaces the whole step-held track for this part. Omitted channels clear. Promotes the draft to v4.");
}
