use serde_json::{json, Value};
use voxlet_authoring::portable::{Output, Session};
use voxlet_compiler::entity::Document;

fn step(session: &mut Session, value: Value) -> Result<Output, String> {
    session.execute(serde_json::from_value(value).unwrap())
}

fn sail() -> Value {
    json!({
        "schema_version":5,"entity_id":"sail","display_name":"帆 🟢",
        "parts":{"flag":{"role":"cloth"}},
        "actions":{"wind":{"beats_ms":[0,100,200],"angles_deg":{"flag":[0,5,0]}}},
        "representations":{"small":{"kind":"pixels","canvas":[12,12],"palette":{"x":"#ffeecc"},
            "layers":[{"part":"flag","offset":[2,3],"frames":[["xx","xx"]]}]},
            "solid":{"kind":"surface","spacing":1,"nodes":{"flag":{"axis":[0,1,0],"patches":{
                "front":{"shape":{"kind":"plane","size":[2,2]},"material":{"rgb":[220,180,90]}}
            }}}}}
    })
}

fn start(review: bool) -> (Session, String) {
    start_with_source(review, sail())
}

fn start_with_source(review: bool, source: Value) -> (Session, String) {
    let mut s = Session::default();
    let raw = source.to_string();
    let split = raw.find("帆").unwrap();
    let first = json!({"op":"append","sequence":0,"text":&raw[..split]});
    let last = json!({"op":"append","sequence":1,"text":&raw[split..]});
    assert!(step(&mut s, last.clone()).is_err());
    assert!(step(
        &mut s,
        json!({"op":"append","sequence":0,"text":"a","block":"../bad"})
    )
    .is_err());
    step(&mut s, first.clone()).unwrap();
    assert!(step(&mut s, first).is_err());
    assert!(step(&mut s, json!({"op":"open"})).is_err());
    assert_eq!(
        step(&mut s, last).unwrap().result["received_bytes"],
        raw.len()
    );
    assert!(step(&mut s, json!({"op":"open","revision":"stale"})).is_err());
    let result = step(
        &mut s,
        json!({"op":"open","policy":{"rules":{"visible":{
        "kind":"visible","rep":"small","action":"wind","part":"flag","min_pixels":1
    }},"visual_review":review}}),
    )
    .unwrap()
    .result;
    assert!(step(&mut s, json!({"op":"open"})).is_err());
    (s, result["revision"].as_str().unwrap().into())
}

fn shift(base: &str, x: i32) -> Value {
    json!({"op":"trial","base_revision":base,"changes":[{"rep":"small","ops":[
        {"part":"flag","op":"shift_layer","action":"wind","beat":1,"delta_px":[x,0]}
    ]}]})
}

#[test]
fn pixel_color_counts_and_recolor_use_the_same_visible_sources() {
    let mut source = sail();
    source["representations"]
        .as_object_mut()
        .unwrap()
        .remove("solid");
    source["parts"]["cover"] = json!({"role":"cap","locked":["color"]});
    source["actions"]["wind"] = json!({"beats_ms":[0,100,200]});
    source["representations"]["small"] = json!({
        "kind":"pixels","canvas":[8,8],"palette":{"01":"#abc","02":"#abcdef80"},
        "layers":[
            {"part":"flag","offset":[1,1],"frames":[["0101010102"]]},
            {"part":"cover","offset":[2,1],"frames":[["0101"]],"keys":{"wind":[{},{},{"hidden":true}]}}
        ]
    });
    let (mut s, base) = start_with_source(false, source);
    let query = |revision: &str, part: &str| {
        json!({"op":"query","revision":revision,
        "request":{"op":"pixel_colors","part":part,"rep":"small","action":"wind"}})
    };
    let original = step(&mut s, query(&base, "flag")).unwrap().result;
    let colors = &original["evidence"]["pixel_colors"];
    assert_eq!(colors["palette"][0]["rgba"], json!([170, 187, 204, 255]));
    assert_eq!(colors["palette"][1]["rgba"], json!([171, 205, 239, 128]));
    assert_eq!(colors["beats"][0]["hits"], json!({"01":2,"02":1}));
    assert_eq!(colors["beats"][2]["hits"], json!({"01":4,"02":1}));
    let cover = step(&mut s, query(&base, "cover")).unwrap().result;
    assert_eq!(
        cover["evidence"]["pixel_colors"]["locked"],
        json!(["color"])
    );
    assert_eq!(
        cover["evidence"]["pixel_colors"]["beats"][2]["hits"],
        json!({})
    );
    let paint = |part: &str, beat: usize| {
        json!({"op":"recolor_visible","part":part,
        "action":"wind","beat":beat,"from":"01","glyph":"03","color":"#bd5212"})
    };
    let trial = |ops: Value| json!({"op":"trial","base_revision":base,"changes":[{"rep":"small","ops":ops}]});
    assert!(step(&mut s, trial(json!([paint("flag", 0), paint("cover", 1)]))).is_err());
    assert_eq!(step(&mut s, query(&base, "flag")).unwrap().result, original);
    let draft = step(&mut s, trial(json!([paint("flag", 0), paint("flag", 2)])))
        .unwrap()
        .result;
    let id = draft["candidate_revision"].as_str().unwrap();
    let changed = step(&mut s, query(id, "flag")).unwrap().result;
    let beats = &changed["evidence"]["pixel_colors"]["beats"];
    assert_eq!(beats[0]["hits"], json!({"03":2,"02":1}));
    assert_eq!(beats[1]["hits"], json!({"01":2,"02":1}));
    assert_eq!(beats[1]["source_frame"], 0);
    assert_eq!(beats[2]["hits"], json!({"03":4,"02":1}));
    assert_eq!(step(&mut s, query(&base, "flag")).unwrap().result, original);
    assert_eq!(
        step(&mut s, query(id, "cover")).unwrap().result["evidence"]["pixel_colors"]["beats"],
        cover["evidence"]["pixel_colors"]["beats"]
    );
    step(&mut s, json!({"op":"discard","candidate_revision":id})).unwrap();
    assert!(step(&mut s, query(id, "flag")).is_err());
}

#[test]
fn off_beat_updates_match_full_replay_and_reopen_without_replacing_the_pixel_asset() {
    let source = include_str!("../../../examples/authoring/inspector/entity.json");
    let mut policy: Value = serde_json::from_str(include_str!(
        "../../../examples/authoring/inspector/checks.json"
    ))
    .unwrap();
    // The portable session cannot approve images. Keep all numerical checks.
    policy["visual_review"] = json!(false);
    let open = |text: &str| {
        let mut session = Session::default();
        step(
            &mut session,
            json!({"op":"append","sequence":0,"text":text}),
        )
        .unwrap();
        let output = step(&mut session, json!({"op":"open","policy":policy})).unwrap();
        (session, output.result)
    };
    let (mut session, opened) = open(source);
    assert_eq!(opened["schema_version"], 5);
    let expected = json!({
        "source_versions":[5],
        "shape_math":voxlet_authoring::shape_math::KINDS,
        "shape_trial":voxlet_authoring::shape_math::EDIT_KINDS,
        "appearance_ops":["edit_drawing","recolor_patch","paint_cells"],
        "key_ops":["insert_key","update_key","remove_key","upsert_param","upsert_driver",
            "remove_driver","upsert_morph_target","remove_morph_target","set_appearance_track"],
        "runtime_capabilities":{"rig_drivers":true,"sparse_morph":true,"discrete_appearance":true,
            "calibration":true,"calibration_deviation":true,"guarded_proposal":true},
        "identity":["grid","groups"],
        "identity_action_match":true,
        "identity_draft":true,
        "identity_form_coverage":true,
        "identity_form_nearest":true,
        "identity_import":true,
        "identity_migration":["edits","reimport"],
        "identity_partition":true,
        "identity_persistence":true,
        "identity_trial":["paint","deform","flow","adapt","coordinate","relay"],
        "track_kinds":["angle","trs"]
    });
    assert_eq!(opened["capabilities"], expected);
    let base = &opened["revision"];
    let trial = json!({"op":"trial","base_revision":base,"changes":[{"rep":"solid","ops":[{
        "op":"insert_key","part":"forearm.r","action":"wave.r","key":{"ms":250,"deg":24}
    }]}]});
    let first = step(&mut session, trial.clone()).unwrap().result;
    let revision = &first["candidate_revision"];
    assert_eq!(first["candidate_schema_version"], 5);
    assert_eq!(
        first["trial"]["eligible"], true,
        "{}",
        first["trial"]["stop"]
    );
    let work = &first["trial"]["work"];
    assert_eq!(work["reused_representations"], json!(["front"]));
    assert_eq!(work["updated_surface_tracks"], json!(["solid"]));
    let checks = &first["trial"]["after"]["checks"];
    assert_eq!(checks["wrist"]["evidence"]["time_ms"], 300);
    for name in ["solid_motion", "front_motion"] {
        let samples = checks[name]["evidence"]["samples"].as_array().unwrap();
        let sample = samples.iter().find(|s| s["time_ms"] == 250).unwrap();
        assert_eq!(sample["source_keys"], json!(["forearm.r"]));
        assert_eq!(sample["sampled_beat"], 2);
        if name == "front_motion" {
            assert_eq!(sample["moving"]["frame"], 3);
        }
    }
    let export = json!({"op":"export","revision":revision});
    let draft = step(&mut session, export.clone()).unwrap();
    let bytes = &draft.files[&format!("sources/{}.json", revision.as_str().unwrap())];
    let doc: Document = serde_json::from_slice(bytes).unwrap();
    assert_eq!(
        doc.actions["wave.r"].tracks["forearm.r"].times().count(),
        14
    );
    assert_eq!(doc.actions["wave.r"].angles_deg["upper.r"].len(), 13);
    assert_eq!(draft.files, doc.archive(None).unwrap().files);
    step(
        &mut session,
        json!({"op":"discard","candidate_revision":revision}),
    )
    .unwrap();
    assert!(step(&mut session, export.clone()).is_err());
    assert_eq!(
        step(&mut session, trial).unwrap().result["candidate_revision"],
        *revision
    );
    let confirm = json!({"op":"accept","base_revision":base,"candidate_revision":revision});
    let accepted = step(&mut session, confirm.clone()).unwrap().result;
    assert_eq!(accepted["schema_version"], 5);
    assert_eq!(accepted["checks"]["checks"], *checks);
    assert!(step(&mut session, confirm).is_err());
    let overwrite = json!({"op":"trial","base_revision":revision,"changes":[{"rep":"solid","ops":[{
        "op":"angle","part":"forearm.r","action":"wave.r","beat":3,"degrees":20
    }]}]});
    assert!(step(&mut session, overwrite).is_err());
    assert_eq!(
        step(&mut session, export.clone()).unwrap().files,
        draft.files
    );
    let (mut reopened, restored) = open(std::str::from_utf8(bytes).unwrap());
    assert_eq!(restored["checks"], accepted["checks"]);
    assert_eq!(step(&mut reopened, export).unwrap().files, draft.files);
}

#[test]
fn a_timed_edit_cannot_skip_goals_and_mixed_geometry_forces_a_rebuild() {
    let (mut session, base) = start(false);
    let mut trial = json!({"op":"trial","base_revision":base,"changes":[{"rep":"solid","ops":[{
        "op":"insert_key","local":true,"action":"wind","part":"flag","key":{"ms":50,"deg":3}
    }]}]});
    let blocked = step(&mut session, trial.clone()).unwrap().result;
    assert_eq!(blocked["trial"]["stop"], "missing_action_goals");
    step(
        &mut session,
        json!({"op":"discard","candidate_revision":blocked["candidate_revision"]}),
    )
    .unwrap();
    trial["changes"][0]["ops"]
        .as_array_mut()
        .unwrap()
        .push(json!({
            "op":"move_patch","part":"flag","patch":"front","delta":[0.25,0,0]
        }));
    let changed = step(&mut session, trial).unwrap().result;
    let work = &changed["trial"]["work"];
    assert!(work.get("updated_surface_tracks").is_none());
    assert_eq!(work["rebuilt_surface_parts"]["solid"], json!(["flag"]));
    let revision = changed["candidate_revision"].as_str().unwrap();
    let archive = step(&mut session, json!({"op":"export","revision":revision})).unwrap();
    let doc: Document =
        serde_json::from_slice(&archive.files[&format!("sources/{revision}.json")]).unwrap();
    assert_eq!(archive.files, doc.archive(None).unwrap().files);
}

#[test]
fn rejects_stale_steps_replays_and_exports_the_exact_accepted_generation() {
    let (mut s, base) = start(false);
    assert!(step(&mut s, shift("stale", 2)).is_err());
    let query = |r: &str| json!({"op":"query","revision":r,"request":{"op":"checks"}});
    let initial = step(&mut s, query(&base)).unwrap().result;
    let rejected = step(&mut s, shift(&base, 14)).unwrap().result;
    let bad = &rejected["candidate_revision"];
    assert_eq!(rejected["trial"]["eligible"], false);
    assert!(step(
        &mut s,
        json!({"op":"accept","base_revision":base,"candidate_revision":bad})
    )
    .is_err());
    assert_eq!(step(&mut s, query(&base)).unwrap().result, initial);
    assert!(step(&mut s, shift(&base, 1)).is_err());
    assert!(step(&mut s, json!({"op":"discard","candidate_revision":base})).is_err());
    step(&mut s, json!({"op":"discard","candidate_revision":bad})).unwrap();
    let changed = step(&mut s, shift(&base, 1)).unwrap().result;
    let candidate = changed["candidate_revision"].as_str().unwrap();
    assert_eq!(changed["trial"]["eligible"], true);
    assert_eq!(
        changed["trial"]["work"]["reused_representations"],
        json!(["solid"])
    );
    assert!(changed.get("candidate").is_none());
    let before = step(&mut s, query(candidate)).unwrap().result;
    assert!(step(
        &mut s,
        json!({"op":"accept","base_revision":"stale","candidate_revision":candidate})
    )
    .is_err());
    let accept = json!({"op":"accept","base_revision":base,"candidate_revision":candidate});
    let accepted = step(&mut s, accept.clone()).unwrap().result;
    assert_eq!(accepted["revision"], candidate);
    assert_eq!(
        accepted["work"]["rebuilt_representations"],
        json!(["small", "solid"])
    );
    assert!(step(&mut s, accept).is_err());
    assert!(step(&mut s, query(&base)).is_err());
    assert_eq!(step(&mut s, query(candidate)).unwrap().result, before);
    let export = step(&mut s, json!({"op":"export","revision":candidate})).unwrap();
    let source = &export.files[&format!("sources/{candidate}.json")];
    let restored: Document = serde_json::from_slice(source).unwrap();
    assert_eq!(export.files, restored.archive(None).unwrap().files);
    assert_eq!(
        export.result["checks"]["artifacts"],
        before["evidence"]["artifacts"]
    );
    let repair = step(
        &mut s,
        json!({"op":"repair","base_revision":candidate,"budget":1}),
    )
    .unwrap();
    assert!(repair.result["candidate_revision"].is_null());
    assert!(step(&mut s, shift(candidate, 1)).is_ok());
}

#[test]
fn session_checks_belong_to_a_single_revision_and_policy() {
    let (mut session, base) = start(false);
    let checks = |rev: &Value| json!({"op":"query","revision":rev,"request":{"op":"checks"}});
    let query = checks(&json!(base));
    let initial = step(&mut session, query.clone()).unwrap().result;
    let mut change = shift(&base, 1);
    change["add_goals"] = json!({"rules":{"larger":{
        "kind":"visible","rep":"small","action":"wind","part":"flag","min_pixels":999
    }}});
    let draft = step(&mut session, change).unwrap().result;
    let trial = &draft["trial"];
    assert_eq!(trial["eligible"], false);
    assert_eq!(trial["before"]["checks"]["larger"]["status"], "fail");
    assert_eq!(trial["before"]["policy_id"], trial["after"]["policy_id"]);
    let result = step(&mut session, checks(&draft["candidate_revision"]))
        .unwrap()
        .result;
    assert_eq!(result["evidence"]["checks"], trial["after"]["checks"]);
    assert_eq!(step(&mut session, query).unwrap().result, initial);
}

#[test]
fn review_cannot_be_bypassed_and_session_scene_checks_pin_the_source() {
    let (mut s, base) = start(true);
    let timed = step(
        &mut s,
        json!({"op":"trial","base_revision":base,
            "changes":[{"rep":"small","ops":[{
                "op":"insert_key","local":true,"action":"wind","part":"flag","key":{"ms":50,"deg":2}
            }]}]
        }),
    )
    .unwrap()
    .result;
    let timed_revision = &timed["candidate_revision"];
    assert_eq!(timed["trial"]["eligible"], true);
    assert_eq!(timed["candidate_schema_version"], 5);
    assert!(step(
        &mut s,
        json!({"op":"accept","base_revision":base,
        "candidate_revision":timed_revision})
    )
    .is_err());
    step(
        &mut s,
        json!({"op":"discard","candidate_revision":timed_revision}),
    )
    .unwrap();
    let changed = step(&mut s, shift(&base, 1)).unwrap().result;
    let rev = &changed["candidate_revision"];
    assert_eq!(changed["trial"]["eligible"], true);
    assert_eq!(changed["requires_visual_review"], true);
    assert!(step(
        &mut s,
        json!({"op":"accept","base_revision":base,"candidate_revision":rev})
    )
    .is_err());
    for rep in ["small", "solid"] {
        let mut request = json!({"op":"scene","directory":"unit","revision":rev,"cast":{
           "id":"pair","assets":{"unit":{"directory":"unit","rep":rep,"revision":rev}},
           "actors":{"a":{"asset":"unit","position":[14,0,0]},"b":{"asset":"unit","position":[-14,0,0]}}
        },"inspection":{"times_ms":[0,100]}});
        let observed = step(&mut s, request.clone()).unwrap();
        assert!(observed.files.is_empty());
        assert_eq!(
            observed.result["inspection"]["samples"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        request["export"] = json!(true);
        assert_eq!(step(&mut s, request.clone()).unwrap().files.len(), 3);
        request["cast"]["assets"]["unit"]["require_approved"] = json!(true);
        assert!(step(&mut s, request.clone()).is_err());
        request["cast"]["assets"]["unit"]["require_approved"] = json!(false);
        request["cast"]["assets"]["unit"]["revision"] = json!(base);
        assert!(step(&mut s, request).is_err());
    }
}

#[test]
fn a_split_reuses_the_covered_layer_and_reopens_with_independent_point_owners() {
    // The rear plane crosses the source-block threshold. The one foreground
    // point has the same local ID as a covered point of a different material.
    let mut front = vec!["00000000"; 33 * 33];
    front[16 * 33 + 16] = "ed1020ff";
    let import: voxlet_authoring::portable::Request = serde_json::from_value(json!({
        "op":"split", "entity_id":"layers", "size":[33,33],
        "input":{"kind":"layers","layers":["123456ff".repeat(33*33), front.concat()]}
    }))
    .unwrap();
    let input = import.run().unwrap().result;
    let mut session = Session::default();
    step(
        &mut session,
        json!({"op":"append","sequence":0,"text":input["candidate"].to_string()}),
    )
    .unwrap();
    let opened = step(&mut session, json!({"op":"open"})).unwrap().result;
    let draft = step(
        &mut session,
        json!({
            "op":"trial", "base_revision":opened["revision"], "changes":[{"rep":"dots","ops":[
                {"op":"split","part":"layer1","patch":"ink","ids":["p16_16"]},
                {"op":"move_patch","part":"target","patch":"ink","delta":[2,0,0]}
            ]}]
        }),
    )
    .unwrap()
    .result;
    let work = &draft["trial"]["work"];
    assert_eq!(work["reused_surface_parts"]["dots"], json!(["layer0"]));
    assert_eq!(
        work["rebuilt_surface_parts"]["dots"],
        json!(["layer1", "target"])
    );
    let revision = &draft["candidate_revision"];
    step(
        &mut session,
        json!({
            "op":"accept","base_revision":opened["revision"],"candidate_revision":revision
        }),
    )
    .unwrap();
    let export = json!({"op":"export","revision":revision});
    let saved = step(&mut session, export.clone()).unwrap().files;
    let manifest: Value =
        serde_json::from_slice(&saved[&format!("sources/{}.json", revision.as_str().unwrap())])
            .unwrap();
    assert_eq!(manifest["schema_version"], 5);
    assert_eq!(manifest["source"]["schema_version"], 5);
    assert_eq!(manifest["revision"], *revision);
    assert_eq!(manifest["source_chunks"], 1);
    drop(session);

    let mut restored = Session::default();
    let sources: Vec<_> = saved
        .iter()
        .filter(|(name, _)| name.starts_with("sources/"))
        .collect();
    assert!(
        sources.len() >= 3,
        "expected a manifest and multiple point blocks"
    );
    for (sequence, (name, bytes)) in sources.into_iter().enumerate() {
        let block = name
            .strip_prefix("sources/blocks/")
            .map(|s| s.trim_end_matches(".json"));
        let text = std::str::from_utf8(bytes).unwrap();
        let chunk = json!({"op":"append","sequence":sequence,"block":block,"text":text});
        step(&mut restored, chunk).unwrap();
    }
    step(&mut restored, json!({"op":"open","revision":revision})).unwrap();
    assert_eq!(step(&mut restored, export).unwrap().files, saved);
    let point = |s: &mut Session, rev: &Value, part: &str| {
        let query = json!({"op":"query","revision":rev,"request":{
            "op":"source","rep":"dots","part":part,"patch":"ink","point_id":"p16_16"
        }});
        step(s, query).unwrap().result["evidence"]["source"]["data"].take()
    };
    let rear = point(&mut restored, revision, "layer0");
    let moved = point(&mut restored, revision, "target");
    assert_eq!(rear["material"]["rgb"], json!([18, 52, 86]));
    assert_eq!(moved["material"]["rgb"], json!([237, 16, 32]));

    let erase = json!({"op":"trial","base_revision":revision,"changes":[{"rep":"dots","ops":[{
        "op":"draw","part":"target","patch":"ink",
        "stroke":{"id":"erase","region":{"kind":"point","id":"p16_16"},"effect":{"kind":"erase"}}
    }]}]});
    let trial = step(&mut restored, erase).unwrap().result;
    assert_eq!(
        trial["trial"]["work"]["rebuilt_surface_parts"]["dots"],
        json!(["target"])
    );
    let next = &trial["candidate_revision"];
    assert_eq!(point(&mut restored, next, "target")["visible"], false);
    assert_eq!(point(&mut restored, next, "layer0"), rear);
}

fn calibrated_trial(s: &mut Session, entity: &str, action: &str, edit: Value) -> Value {
    use std::collections::BTreeMap;
    use voxlet_authoring::calibration::CalibrationProject;
    use voxlet_authoring::scene::measure::{DeviationReport, ObservedViewMeasurement};

    let base = &edit["base_revision"];
    let rep = edit["changes"][0]["rep"].as_str().unwrap();
    let op = &edit["changes"][0]["ops"][0];
    // Controlled observations to exercise eligibility, independent of GPU rendering.
    let mut fit = json!({
        "view_id":"front","role":"fit","yaw_deg":0,"time_ms":100,"locked":true,
        "reference":{"content_id":"0123456789abcdef","license_scope":"local",
            "natural_size":[100,100],"crop_rect":[0,0,100,100]},
        "camera":{"target":[0,0,0],"yaw_deg":0,"pitch_deg":0,"ortho_height":40,"size":[100,100]},
        "render":{"lighting":"studio","shading":"raw","outline":false,
            "detail":"full","lod_bias":1,"particle_budget":10000},
        "anchors":[
            {"id":"top","role":"fit","image_px":[20,10],"canvas_px":[20,10]},
            {"id":"foot","role":"fit","image_px":[20,90],"canvas_px":[20,90]},
            {"id":"tip","role":"validation","image_px":[50,50],"canvas_px":[50,50]}
        ]
    });
    let mut side = fit.clone();
    side["view_id"] = json!("side");
    side["role"] = json!("holdout");
    side["yaw_deg"] = json!(45);
    side["reference"]["content_id"] = json!("fedcba9876543210");
    side["anchors"] = json!([fit["anchors"][2]]);
    fit["locked_transform"] = json!({"tx":0,"ty":0,"scale":1,"rotation_rad":0});
    let project: CalibrationProject = serde_json::from_value(json!({
        "schema_version":1,"entity_id":entity,"entity_revision":base,
        "views":{"front":fit,"side":side}
    }))
    .unwrap();
    let saved = step(s, json!({"op":"save_calibration","project":project}))
        .unwrap()
        .result;
    let candidate = step(s, edit.clone()).unwrap().result["candidate_revision"].take();
    step(s, json!({"op":"discard","candidate_revision":candidate})).unwrap();
    let measure = |x: f32| {
        let observed = |x| ObservedViewMeasurement {
            contour_iou: Some(0.9),
            observed_anchors_px: BTreeMap::from([("tip".into(), Some([x, 50.0]))]),
            ..Default::default()
        };
        let obs = BTreeMap::from([
            ("front".into(), observed(x)),
            ("side".into(), observed(52.0)),
        ]);
        DeviationReport::compute(&project, rep, action, 100, false, 10000, &obs).unwrap()
    };
    let mut changed = measure(51.0);
    changed.entity_revision = candidate.as_str().unwrap().into();
    json!({
        "op":"propose_calibration",
        "spec":{
            "base_revision":base,"calibration_revision":saved["calibration_revision"],
            "allowed_reps":[rep],"allowed_parts":[op["part"]],"allowed_ops":[op["op"]],
            "reason":"align the tip","expected_improvement":"2 px to 1 px","max_budget":1,
            "mutations":edit["changes"]
        },
        "base_deviation":measure(52.0),"candidate_deviation":changed
    })
}

#[test]
fn single_rep_calibration_cannot_change_a_shared_action() {
    for op in [
        json!({"op":"angle","beat":1,"degrees":9}),
        json!({"op":"insert_key","key":{"ms":50,"deg":3}}),
        json!({"op":"update_key","key":{"ms":100,"deg":9}}),
        json!({"op":"remove_key","ms":100}),
    ] {
        let (mut session, base) = start(false);
        let mut edit = shift(&base, 1);
        edit["changes"][0]["ops"][0] = op;
        edit["changes"][0]["ops"][0]["part"] = json!("flag");
        edit["changes"][0]["ops"][0]["action"] = json!("wind");
        // Ordinary trials can still edit the shared track. A proposal scoped
        // to the pixel representation must leave the surface motion alone.
        let request = calibrated_trial(&mut session, "sail", "wind", edit);
        assert!(
            step(&mut session, request).is_err_and(|e| e.contains("unauthorized representation"))
        );
    }

    let mut source = sail();
    source["params"] = json!({
        "gust":{"kind":"scalar","default_value":0.5,"min":0.0,"max":1.0}
    });
    let (mut session, base) = start_with_source(false, source);
    let mut edit = shift(&base, 1);
    edit["changes"][0]["ops"][0] = json!({
        "op":"update_key","part":"flag","action":"wind","local":true,"key":{"ms":100,"deg":9}
    });
    let request = calibrated_trial(&mut session, "sail", "wind", edit);
    let proposal = step(&mut session, request).unwrap().result;
    let revision = proposal["candidate_revision"].as_str().unwrap();
    let archive = step(&mut session, json!({"op":"export","revision":revision})).unwrap();
    let doc: Document =
        serde_json::from_slice(&archive.files[&format!("sources/{revision}.json")]).unwrap();
    assert_eq!(doc.schema_version, 5);
    assert_eq!(doc.params["gust"].default_value, 0.5);
    assert_eq!(doc.actions["wind"].angle_at("small", "flag", 100), Some(9.));
    assert_eq!(doc.actions["wind"].angle_at("solid", "flag", 100), Some(5.));
}

#[test]
fn portable_sparse_calibration_proposal_enforces_visual_review_handoff() {
    let mut session = Session::default();
    let source = include_str!("../../../examples/authoring/bust/entity.json");
    let doc: Value = serde_json::from_str(source).unwrap();
    let policy: Value =
        serde_json::from_str(include_str!("../../../examples/authoring/bust/checks.json")).unwrap();
    step(
        &mut session,
        json!({"op":"append","sequence":0,"text":source}),
    )
    .unwrap();
    let base = step(&mut session, json!({"op":"open","policy":policy}))
        .unwrap()
        .result["revision"]
        .take();
    let mut target = doc["representations"]["solid"]["morph_targets"]["blink_l"].clone();
    target["base_geometry_revision"] = base.clone();
    target["deltas"][1]["pos_delta"][2] = json!(-0.72);
    let edit = json!({"op":"trial","base_revision":base,"changes":[{"rep":"solid","ops":[{
        "op":"upsert_morph_target","part":"eyelid.l","name":"blink_l","spec":target
    }]}]});
    let request = calibrated_trial(&mut session, "bust_study", "turn_live", edit);
    let mut stale = request.clone();
    stale["spec"]["mutations"][0]["ops"][0]["spec"]["deltas"][1]["address"]["point_id"] =
        json!("missing");
    assert!(step(&mut session, stale).is_err());
    let mut regression = request.clone();
    regression["candidate_deviation"]["views"][1]["contour_iou"] = json!(0.7);
    let failed = step(&mut session, regression).unwrap().result;
    assert_eq!(failed["calibration_audit"]["neighbor_regressed"], true);
    assert_eq!(failed["trial"]["eligible"], false);
    step(
        &mut session,
        json!({"op":"discard","candidate_revision":failed["candidate_revision"]}),
    )
    .unwrap();
    // Improving just the held-out angle must not select the candidate.
    let mut leaked = request.clone();
    let views = leaked["candidate_deviation"]["views"]
        .as_array_mut()
        .unwrap();
    let (front, side) = views.split_at_mut(1);
    std::mem::swap(
        &mut front[0]["anchor_errors"],
        &mut side[0]["anchor_errors"],
    );
    let blocked = step(&mut session, leaked).unwrap().result;
    assert_eq!(
        blocked["calibration_audit"]["stop_reason"],
        "no_improvement"
    );
    assert_eq!(blocked["trial"]["eligible"], false);
    step(
        &mut session,
        json!({"op":"discard","candidate_revision":blocked["candidate_revision"]}),
    )
    .unwrap();
    let proposal = step(&mut session, request.clone()).unwrap().result;
    assert_eq!(proposal["handoff_required"], true);
    assert_eq!(
        proposal["calibration_audit"]["eligible_for_human_review"],
        true
    );
    assert_eq!(
        proposal["calibration_audit"]["candidate_deviation"],
        request["candidate_deviation"]
    );
    let cand = &proposal["candidate_revision"];
    let confirm = json!({"op":"accept","base_revision":base,"candidate_revision":cand});
    assert!(step(&mut session, confirm).is_err_and(|e| e.contains("visual review")));
    let exported = step(&mut session, json!({"op":"export","revision":cand})).unwrap();
    assert_eq!(exported.result["requires_visual_review"], true);
    assert!(step(&mut session, json!({"op":"export","revision":base})).is_ok());
}

#[test]
fn calibration_proposal_rejects_a_fit_view_relabelled_as_a_holdout() {
    let (mut s, base) = start(false);
    let mut request = calibrated_trial(&mut s, "sail", "wind", shift(&base, 1));
    let source = step(&mut s, json!({"op":"get_calibration"}))
        .unwrap()
        .result;
    let mut repeated = source["project"].clone();
    repeated["views"]["side"]["reference"] =
        source["project"]["views"]["front"]["reference"].clone();
    let mut wrapped = source["project"].clone();
    wrapped["views"]["side"]["yaw_deg"] = json!(360);
    for project in [repeated, wrapped] {
        let saved = step(&mut s, json!({"op":"save_calibration","project":project})).unwrap();
        for field in ["spec", "base_deviation", "candidate_deviation"] {
            request[field]["calibration_revision"] = saved.result["calibration_revision"].clone();
        }
        assert!(step(&mut s, request.clone()).is_err_and(|e| e.contains("independent angle")));
    }
}

#[test]
fn portable_calibration_rejects_missing_or_mismatched_evidence() {
    let (mut s, base) = start(false);
    let request = calibrated_trial(&mut s, "sail", "wind", shift(&base, 1));
    let cand = &request["candidate_deviation"]["entity_revision"];
    let accept = json!({"op":"accept","base_revision":base,"candidate_revision":cand});
    let (mut empty, _) = start(false);
    assert!(step(&mut empty, request.clone()).is_err());
    for (path, value) in [
        ("/spec/base_revision", json!("stale")),
        ("/spec/calibration_revision", json!("stale")),
        ("/spec/max_budget", json!(0)),
        ("/base_deviation/entity_revision", cand.clone()),
        ("/candidate_deviation/entity_revision", json!(base)),
        ("/candidate_deviation/calibration_revision", json!("stale")),
        ("/candidate_deviation/point_budget", json!(100)),
        (
            "/candidate_deviation/views",
            json!([request["candidate_deviation"]["views"][0]]),
        ),
    ] {
        let mut bad = request.clone();
        *bad.pointer_mut(path).unwrap() = value;
        assert!(step(&mut s, bad).is_err(), "{path}");
    }
    for (missing, reason) in [
        (Some("base_deviation"), "insufficient_evidence"),
        (Some("candidate_deviation"), "insufficient_evidence"),
        (None, "no_improvement"),
    ] {
        let mut bad = request.clone();
        if let Some(key) = missing {
            bad[key] = Value::Null;
        } else {
            bad["candidate_deviation"]["views"] = request["base_deviation"]["views"].clone();
        }
        let output = step(&mut s, bad).unwrap().result;
        assert_eq!(output["trial"]["eligible"], false);
        assert_eq!(output["calibration_audit"]["stop_reason"], reason);
        assert!(step(&mut s, accept.clone()).is_err());
        step(&mut s, json!({"op":"discard","candidate_revision":cand})).unwrap();
    }
    let proposal = step(&mut s, request).unwrap().result;
    assert_eq!(proposal["trial"]["eligible"], true);
    assert_eq!(
        step(&mut s, accept.clone()).unwrap().result["revision"],
        accept["candidate_revision"]
    );
    assert!(step(&mut s, accept).is_err());
}

#[test]
fn calibration_updates_supersede_drafts_and_reopen_requires_the_matching_project() {
    let (mut s, base) = start(false);
    let request = calibrated_trial(&mut s, "sail", "wind", shift(&base, 1));
    let cand = &request["candidate_deviation"]["entity_revision"];
    let accept = json!({"op":"accept","base_revision":base,"candidate_revision":cand});
    let calibration = json!({"op":"get_calibration"});
    let snapshot = step(&mut s, calibration.clone()).unwrap().result;
    let saved = json!({"op":"save_calibration","project":snapshot["project"]});
    let export = json!({"op":"export","revision":base});
    let files = step(&mut s, export.clone()).unwrap().files;

    let mut update = saved.clone();
    update["project"]["views"]["front"]["camera"]["ortho_height"] = json!(44);
    let mut image = snapshot["project"]["views"]["front"]["reference"].clone();
    image["content_id"] = json!("0011223344556677");
    for change in [
        update,
        json!({"op":"relink_calibration","view_id":"front","image":image}),
    ] {
        assert_eq!(
            step(&mut s, request.clone()).unwrap().result["trial"]["eligible"],
            true
        );
        let edited = step(&mut s, change).unwrap().result;
        assert_ne!(
            edited["calibration_revision"],
            snapshot["calibration_revision"]
        );
        assert!(step(&mut s, accept.clone()).is_err_and(|e| e.contains("superseded")));
        step(&mut s, saved.clone()).unwrap();
        assert!(step(&mut s, accept.clone()).is_err());
        step(&mut s, json!({"op":"discard","candidate_revision":cand})).unwrap();
        assert_eq!(step(&mut s, export.clone()).unwrap().files, files);
    }
    drop(s);

    // Session storage belongs to the host. Restore source and references independently.
    let mut restored = Session::default();
    let text = std::str::from_utf8(&files[&format!("sources/{base}.json")]).unwrap();
    step(
        &mut restored,
        json!({"op":"append","sequence":0,"text":text}),
    )
    .unwrap();
    step(&mut restored, json!({"op":"open","revision":base})).unwrap();
    assert!(step(&mut restored, calibration.clone()).unwrap().result["project"].is_null());
    assert!(step(&mut restored, accept.clone()).is_err());
    let mut wrong = saved.clone();
    wrong["project"]["entity_revision"] = cand.clone();
    assert!(step(&mut restored, wrong).is_err());
    step(&mut restored, saved.clone()).unwrap();
    assert_eq!(step(&mut restored, calibration).unwrap().result, snapshot);
    assert_eq!(step(&mut restored, export).unwrap().files, files);
    step(&mut restored, request).unwrap();
    step(&mut restored, accept).unwrap();
    assert!(step(&mut restored, saved).is_err());
}
