use serde_json::{json, Value};
use voxlet_authoring::portable::{Output, Session};
use voxlet_compiler::entity::Document;

fn step(session: &mut Session, value: Value) -> Result<Output, String> {
    session.execute(serde_json::from_value(value).unwrap())
}

fn start(review: bool) -> (Session, String) {
    let source = json!({
        "schema_version":2,"entity_id":"sail","display_name":"帆 🟢",
        "parts":{"flag":{"role":"cloth"}},
        "actions":{"wind":{"beats_ms":[0,100,200],"angles_deg":{"flag":[0,5,0]}}},
        "representations":{"small":{"kind":"pixels","canvas":[12,12],"palette":{"x":"#ffeecc"},
            "layers":[{"part":"flag","offset":[2,3],"frames":[["xx","xx"]]}]},
            "solid":{"kind":"surface","spacing":1,"nodes":{"flag":{"axis":[0,1,0],"patches":{
                "front":{"shape":{"kind":"plane","size":[2,2]},"material":{"rgb":[220,180,90]}}
            }}}}}
    });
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
    assert_eq!(opened["schema_version"], 2);
    assert_eq!(
        opened["capabilities"],
        json!({
            "source_versions":[2,3],"key_ops":["insert_key","update_key","remove_key"],
            "track_kinds":["angle","trs"]
        })
    );
    let base = &opened["revision"];
    let trial = json!({"op":"trial","base_revision":base,"changes":[{"rep":"solid","ops":[{
        "op":"insert_key","part":"forearm.r","action":"wave.r","key":{"ms":250,"deg":24}
    }]}]});
    let first = step(&mut session, trial.clone()).unwrap().result;
    let revision = &first["candidate_revision"];
    assert_eq!(first["candidate_schema_version"], 3);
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
    assert_eq!(accepted["schema_version"], 3);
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
    assert_eq!(timed["candidate_schema_version"], 3);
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
    assert_eq!(manifest["schema_version"], 2);
    assert_eq!(manifest["source"]["schema_version"], 2);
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
