use super::{edit_schema, source_example, DRIVER_SOURCE};
use crate::commands::entity::operations::dispatch;
use serde_json::{json, Value};
use voxlet_authoring::{
    guard::Policy,
    portable::capabilities,
    query::Query,
    repository::{Command, Request},
};
use voxlet_compiler::{
    entity::{Document, Edit, Lock},
    media::storage::ScratchDir,
};

fn operation_schema(schema: &Value) -> &Value {
    &schema["properties"]["changes"]["items"]["properties"]["ops"]["items"]
}

fn rule<'a>(operation: &'a Value, name: &str) -> &'a Value {
    &operation["allOf"]
        .as_array()
        .unwrap()
        .iter()
        .find(|branch| branch["if"]["properties"]["op"]["const"] == name)
        .unwrap()["then"]
}

#[test]
fn trial_examples_match_the_real_parser_locks_and_version_upgrade() {
    let schema = edit_schema();
    let operation = operation_schema(&schema);
    let published = operation["properties"]["op"]["enum"].as_array().unwrap();
    for op in capabilities()["key_ops"].as_array().unwrap() {
        assert!(published.contains(op), "missing {op}");
    }
    assert!(!published.contains(&json!("set_action_provenance")));

    // Start with the v3 geometry in the public v4 example, before the two
    // control declarations. Each removal exercises the preceding upsert.
    let mut doc: Document = serde_json::from_value((DRIVER_SOURCE.example)()).unwrap();
    doc.schema_version = 3;
    doc.params.clear();
    doc.drivers.clear();
    doc.actions.get_mut("swing").unwrap().param_tracks.clear();
    for (op, lock) in [
        ("upsert_param", Lock::Motion),
        ("upsert_driver", Lock::Motion),
        ("remove_driver", Lock::Motion),
        ("upsert_morph_target", Lock::Shape),
        ("remove_morph_target", Lock::Shape),
        ("set_appearance_track", Lock::Motion),
    ] {
        let branch = rule(operation, op);
        let mut example = branch["examples"][0].clone();
        let base = doc.revision().unwrap();
        if op == "upsert_morph_target" {
            example["spec"]["base_geometry_revision"] = json!(base);
        }
        assert_eq!(example["op"], op);
        assert_eq!(branch["additionalProperties"], false);
        for field in branch["required"].as_array().unwrap() {
            let field = field.as_str().unwrap();
            assert!(branch["properties"].get(field).is_some());
            let mut invalid = example.clone();
            invalid.as_object_mut().unwrap().remove(field).unwrap();
            assert!(
                serde_json::from_value::<Edit>(invalid).is_err(),
                "{op}.{field}"
            );
        }
        let command: Command = serde_json::from_value(json!({
            "mode":"trial","operation_id":op,"base_revision":base,
            "changes":[{"rep":"solid","ops":[example]}]
        }))
        .unwrap();
        let Request::Trial { changes, .. } = command.request else {
            panic!("expected an ordinary trial");
        };
        let mut locked = doc.clone();
        locked.parts.get_mut("bar").unwrap().locked.insert(lock);
        if op == "upsert_morph_target" {
            // A stale geometry revision would mask the shape lock.
            example["spec"]["base_geometry_revision"] = json!(locked.revision().unwrap());
        }
        let edit = serde_json::from_value(example).unwrap();
        assert!(
            locked
                .edited("solid", &[edit])
                .unwrap_err()
                .contains("locked"),
            "{op}"
        );
        let trial = Policy::default().trial(&doc, &changes).unwrap();
        assert_eq!(doc.revision().unwrap(), base);
        doc = trial.candidate;
        assert_eq!(doc.schema_version, 4);
    }
}

#[test]
fn calibration_is_a_subset_of_trial_driver_permissions() {
    let schema = edit_schema();
    let trial = &rule(operation_schema(&schema), "upsert_driver")["properties"]["spec"];
    let calibration = &schema["properties"]["spec"]["properties"];
    let operations = &calibration["mutations"]["items"]["properties"]["ops"]["items"];
    let allowed = &calibration["allowed_ops"]["items"]["enum"];
    assert_eq!(
        *allowed,
        json!([
            "angle",
            "shift_layer",
            "insert_key",
            "update_key",
            "remove_key",
            "upsert_driver",
            "upsert_morph_target"
        ])
    );
    assert_eq!(operations["properties"]["op"]["enum"], *allowed);
    let guarded = &operations["oneOf"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["properties"]["op"]["const"] == "upsert_driver")
        .unwrap()["properties"]["spec"];
    let targets = |schema: &Value| {
        schema["oneOf"]
            .as_array()
            .unwrap()
            .iter()
            .map(|branch| branch["properties"]["target"]["properties"]["kind"]["const"].clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        json!(targets(trial)),
        json!([
            "bone_angle",
            "bone_trs",
            "morph_weight",
            "part_visibility",
            "part_material"
        ])
    );
    assert_eq!(
        json!(targets(guarded)),
        json!(["bone_angle", "bone_trs", "morph_weight"])
    );
    assert!(guarded["required"]
        .as_array()
        .unwrap()
        .contains(&json!("rep")));
    assert_eq!(guarded["properties"]["rep"]["type"], "string");
    assert!(!trial["required"]
        .as_array()
        .unwrap()
        .contains(&json!("rep")));
}

#[test]
fn public_trial_examples_promote_only_the_draft_and_expose_the_driver() {
    let scratch = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let path = scratch.path().join("control");
    let original = dispatch(
        true,
        &path,
        json!({"mode":"create","source":source_example()}),
        None,
    )
    .unwrap();
    let base = &original["revision"];
    let schema = edit_schema();
    let operation = operation_schema(&schema);
    let trial = dispatch(
        true,
        &path,
        json!({"mode":"trial","base_revision":base,"operation_id":"control",
        "changes":[{"rep":"solid","ops":[
            rule(operation,"upsert_param")["examples"][0],
            rule(operation,"upsert_driver")["examples"][0]
        ]}]}),
        None,
    )
    .unwrap();
    assert_eq!(trial["candidate_schema_version"], 4);
    assert_eq!(trial["active_revision"], *base);
    let describe = |draft| dispatch(false, &path, json!({"op":"describe"}), draft).unwrap();
    let current = describe(None);
    let draft = describe(Some("control"));
    assert_eq!(current["revision"], *base);
    assert_eq!(current["evidence"]["schema_version"], 2);
    assert_eq!(current["evidence"]["params"], json!({}));
    assert_eq!(draft["revision"], trial["entry"]["candidate_revision"]);
    assert_eq!(draft["evidence"]["schema_version"], 4);
    assert_eq!(draft["evidence"]["params"]["deflection"]["max"], 1.0);
    assert_eq!(
        draft["evidence"]["drivers"]["deflect_bar"]["target"]["part"],
        "bar"
    );
    assert_eq!(draft["evidence"]["actions"], current["evidence"]["actions"]);
}

#[test]
fn describe_scopes_controls_to_selected_parts_without_copying_geometry() {
    let mut source = (DRIVER_SOURCE.example)();
    source["representations"]
        .as_object_mut()
        .unwrap()
        .remove("front");
    source["parts"]["base"] = json!({"role":"support","locked":["motion"]});
    source["parts"]["bar"]["parent"] = json!("base");
    source["representations"]["solid"]["nodes"]["base"] = json!({"patches":{"foot":{
        "material":{"rgb":[50,50,50]},"shape":{"kind":"box","size":[3,3,1]}
    }}});
    source["representations"]["solid"]["materials"] = json!({"blue":{"rgb":[0,50,255]}});
    let mut doc: Document = serde_json::from_value(source).unwrap();
    let schema = edit_schema();
    let mut example = rule(operation_schema(&schema), "upsert_morph_target")["examples"][0].clone();
    example["spec"]["base_geometry_revision"] = json!(doc.revision().unwrap());
    doc = doc
        .edited("solid", &[serde_json::from_value(example).unwrap()])
        .unwrap();
    let describe = |part: &str| {
        let query: Query =
            serde_json::from_value(json!({"op":"describe","selector":{"id":part}})).unwrap();
        query.run(&doc, &Policy::default()).unwrap()["evidence"].clone()
    };
    let base = describe("base");
    assert_eq!(base["parts"]["base"]["source"]["locked"], json!(["motion"]));
    assert_eq!(base["params"], json!({}));
    assert_eq!(base["drivers"], json!({}));
    assert!(base["representations"]["solid"]
        .get("morph_targets")
        .is_none());
    let bar = describe("bar");
    assert_eq!(
        bar["actions"]["swing"]["param_tracks"]["deflection"][1]["value"],
        0.25
    );
    assert_eq!(
        bar["drivers"]["deflect_bar"]["input"]["param"],
        "deflection"
    );
    assert_eq!(bar["params"]["deflection"]["allow_host"], true);
    assert_eq!(
        bar["representations"]["solid"]["material_ids"],
        json!(["blue"])
    );
    assert_eq!(
        bar["representations"]["solid"]["morph_targets"],
        json!({"bend_tip":{"part":"bar"}})
    );
}
