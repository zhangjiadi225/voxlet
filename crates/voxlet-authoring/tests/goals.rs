#![cfg(not(target_arch = "wasm32"))]
use serde_json::{json, Value};
use voxlet_authoring::{
    guard::{Policy, Status},
    query::Query,
    repository::{catalog::Search, Command, Index},
    scene::{Cast, Selection},
};
use voxlet_compiler::{entity::Document, media::storage::ScratchDir};

fn source() -> Document {
    serde_json::from_value(json!({
        "schema_version":2,"entity_id":"mechanism",
        "parts":{"arm":{"role":"pivot"},"tip":{"role":"tip","parent":"arm"}},
        "representations":{
            "card":{"kind":"pixels","canvas":[8,8],"palette":{"x":"#ffaabb"},"layers":[
                {"part":"arm","offset":[3,3],"frames":[["x"]]},
                {"part":"tip","offset":[1,0],"frames":[["x"]]}]},
            "model":{"kind":"surface","spacing":0.5,"nodes":{
                "arm":{"axis":[0,0,1]},"tip":{"offset":[3,0,0],
                "patches":{"p":{"material":{"rgb":[2,8,80]},"shape":{"kind":"plane","size":[2,2]}}}}
            }}}
    }))
    .unwrap()
}
fn command(id: &str, revision: &str, mut request: Value) -> Command {
    request["operation_id"] = json!(id);
    request["base_revision"] = json!(revision);
    serde_json::from_value(request).unwrap()
}
fn policy() -> Policy {
    serde_json::from_value(json!({"rules":{"keep":{"rep":"card","kind":"visible","action":"__rest","part":"arm","min_pixels":1}}})).unwrap()
}
fn motion() -> Value {
    json!({"mode":"trial","changes":[{"rep":"model","ops":[{"part":"arm","op":"animate","action":"lift","beats_ms":[0,200],"angles_deg":[0,90]}]}]})
}
fn additional() -> Value {
    json!({"rules":{
        "touch":{"rep":"card","kind":"pixel_contact","action":"lift","beat":0,"first":"tip","second":"arm"},
        "probe":{"rep":"model","kind":"posed_ray","action":"lift","beat":1,"origin":[0,3,5],"direction":[0,0,-1],
            "expect":{"kind":"hit","target":{"part":"tip","patch":"p"}}}
    }})
}

#[test]
fn a_new_action_needs_its_own_goals_and_restoring_a_version_keeps_its_goals() {
    let tmp = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let root = tmp.path();
    let source = source();
    let revision = source.revision().unwrap();
    Index::create(root, &source, policy()).unwrap();
    let entry = Index::apply(root, &command("bare", &revision, motion())).unwrap();
    assert!(!entry.eligible);
    let audit = Index::open(root)
        .unwrap()
        .trial_result(root, "bare")
        .unwrap();
    assert_eq!(audit["stop"], "missing_action_goals");
    assert_eq!(audit["tracks"].as_array().unwrap().len(), 2);
    let mut attempt = motion();
    attempt["add_goals"] = additional();
    let good = Index::apply(root, &command("success", &revision, attempt.clone())).unwrap();
    let draft = Index::open(root).unwrap().draft(root, "success").unwrap();
    assert!(good.eligible, "{:?}", draft.report.checks);
    assert_eq!(draft.report.checks["touch"].status, Status::Pass);
    assert_eq!(draft.report.checks["probe"].evidence["hit"]["part"], "tip");
    assert!(draft.approved_actions().is_empty());
    attempt["add_goals"]["rules"]["keep"] =
        json!({"rep":"card","kind":"visible","action":"__rest","part":"arm","min_pixels":0});
    assert!(Index::apply(root, &command("replace", &revision, attempt)).is_err());
    let next = good.candidate_revision;
    Index::apply(
        root,
        &command(
            "success",
            &revision,
            json!({"mode":"accept","candidate_revision":next}),
        ),
    )
    .unwrap();
    let index = Index::open(root).unwrap();
    let snapshot = index.current(root).unwrap();
    assert_eq!(snapshot.approved_actions()["model"], ["lift"]);
    assert_eq!(index.policy_for(&snapshot).unwrap().rules.len(), 3);
    let bad = Index::apply(
        root,
        &command(
            "break",
            &next,
            json!({"mode":"trial","changes":[{"rep":"card",
        "ops":[{"part":"tip","op":"shift_layer","action":"lift","beat":0,"delta_px":[1,0]}]}]}),
        ),
    )
    .unwrap();
    assert!(!bad.eligible);
    for (id, base, target, count) in [
        ("restore", &next, &revision, 1),
        ("redo", &revision, &next, 3),
    ] {
        Index::apply(
            root,
            &command(id, base, json!({"mode":"restore","revision":target})),
        )
        .unwrap();
        let index = Index::open(root).unwrap();
        assert_eq!(
            index
                .policy_for(&index.current(root).unwrap())
                .unwrap()
                .rules
                .len(),
            count
        );
    }
}

#[test]
fn empty_goals_can_save_work_without_approving_it() {
    let source = source();
    let trial = Policy::default()
        .trial(
            &source,
            &serde_json::from_value::<Vec<_>>(motion()["changes"].clone()).unwrap(),
        )
        .unwrap();
    assert!(trial.eligible && !trial.configured && !trial.after.passed());
    assert_eq!(trial.stop, "unchecked");
    assert!(trial
        .tracks
        .iter()
        .all(|v| v.playback_error.is_none() && !v.uncovered.is_empty()));
}

#[test]
fn an_inherited_key_needs_a_goal_that_observes_the_affected_time_and_representation() {
    let mut source = source();
    source.actions.insert(
        "lift".into(),
        serde_json::from_value(json!({
            "beats_ms":[0,100,200,300,400],"angles_deg":{"arm":[0,0,0,0,0]}
        }))
        .unwrap(),
    );
    let fixed = json!({"rep":"model","kind":"separation","action":"lift","beat":3,
        "a":{"part":"arm"},"b":{"part":"tip"},"minimum":1});
    let mut policy: Policy = serde_json::from_value(json!({"rules":{"end":fixed}})).unwrap();
    let changes = serde_json::from_value::<Vec<_>>(json!([{"rep":"model","ops":[{
        "op":"insert_key","action":"lift","part":"arm","key":{"ms":250,"deg":24}
    }]}]))
    .unwrap();
    let trial = policy.trial(&source, &changes).unwrap();
    assert_eq!(trial.stop, "missing_action_goals");
    assert_eq!(trial.tracks.len(), 1);
    assert!(trial.tracks[0].uncovered.contains("arm"));
    let rule = json!({"rep":"model","kind":"separation","action":"lift",
        "a":{"part":"tip"},"b":{"part":"arm"},"minimum":1});
    policy
        .rules
        .insert("clearance".into(), serde_json::from_value(rule).unwrap());
    let trial = policy.trial(&source, &changes).unwrap();
    assert!(trial.eligible);
    assert_eq!(trial.tracks[0].rep, "model");
    assert_eq!(
        trial.before.artifacts["card"],
        trial.after.artifacts["card"]
    );
    let query = |request| {
        serde_json::from_value::<Query>(request)
            .unwrap()
            .run(&trial.candidate, &policy)
            .unwrap()["evidence"]
            .clone()
    };
    let trace = query(json!({"op":"trace","rep":"model","action":"lift",
        "marker":{"part":"tip"},"times_ms":[225,250,300]}));
    let samples = &trace["samples"];
    assert_eq!(samples[0]["extra"], true);
    assert_eq!(samples[1]["extra"], false);
    assert_eq!(samples[1]["source_keys"], json!(["arm"]));
    assert_eq!(samples[1]["sampled_beat"], 2);
    assert!(samples[1].get("beat").is_none());
    assert_eq!(samples[2]["beat"], 3);
    let action = query(json!({"op":"action","action":"lift"}));
    assert!(action["source"]["tracks"]["arm"].is_object());
    assert_eq!(
        action["pattern"]["tracks"]["arm"]["track"]["keys"],
        action["source"]["tracks"]["arm"]["keys"]
    );
    assert_eq!(action["pattern"]["schema_version"], 2);

    // 237 disappears from the schedule after deletion. Confirmation must
    // explicitly observe it without adding history-dependent report samples.
    let inserted = trial
        .candidate
        .edited(
            "model",
            &[serde_json::from_value(json!({
                "op":"insert_key","action":"lift","part":"arm","key":{"ms":237,"deg":18}
            }))
            .unwrap()],
        )
        .unwrap();
    let deleted = policy
        .trial(
            &inserted,
            &[serde_json::from_value(json!({
                "rep":"model","ops":[{"op":"remove_key","action":"lift","part":"arm","ms":237}]
            }))
            .unwrap()],
        )
        .unwrap();
    assert!(deleted.eligible);
    assert_eq!(deleted.after.revision, trial.after.revision);
    assert_eq!(
        deleted.after.checks["clearance"].evidence,
        trial.after.checks["clearance"].evidence
    );
    let extra = &deleted.tracks[0].supplemental_checks["clearance"];
    assert!(extra.evidence["samples"]
        .as_array()
        .unwrap()
        .iter()
        .any(|s| s["time_ms"] == 237));
}
#[test]
fn ordinary_exports_can_be_adopted_and_approval_is_action_scoped() {
    let tmp = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let root = tmp.path();
    let doc = source();
    let revision = doc.revision().unwrap();
    let export = root.join("export");
    doc.build(&export, None).unwrap();
    let project = root.join("project");
    assert!(Index::adopt(&export, "wrong", &project, policy()).is_err());
    Index::adopt(&export, &revision, &project, Default::default()).unwrap();
    let hits = Search::default().scan(root).unwrap().matches;
    assert!(hits[0].can_adopt && !hits[0].transactional && hits[1].transactional);
    assert!(hits[1].approved_actions.is_empty());
    let cast = |rep: &str| -> Cast {
        serde_json::from_value(json!({"id":"ready","assets":{"unit":{"rep":rep,"directory":"project","require_approved":true}},
        "actors":{"item":{"asset":"unit"}}})).unwrap()
    };
    assert!(cast("card").resolve(root).is_err());
    assert!(Index::apply(
        &project,
        &command("bare", &revision, json!({"mode":"approve"}))
    )
    .is_err());
    Index::apply(
        &project,
        &command(
            "approve",
            &revision,
            json!({"mode":"approve","add_goals":policy()}),
        ),
    )
    .unwrap();
    let mut scene = cast("card").resolve(root).unwrap();
    assert!(scene
        .perform(
            &Selection::Id {
                actor: "item".into()
            },
            "lift"
        )
        .is_err());
    assert!(cast("model").resolve(root).is_err());
    let search = Search {
        representations: vec!["card".into()],
        approved: true,
        ..Default::default()
    };
    assert_eq!(search.scan(root).unwrap().matches.len(), 1);
    assert!(Index::open(&export).is_err());
}

#[test]
fn named_contact_intent_follows_roles_when_part_names_change() {
    let mut doc = source();
    let mut value = serde_json::to_value(&doc).unwrap();
    value["actions"] = json!({"lift":{"beats_ms":[0,200],"angles_deg":{"arm":[0,90]}}});
    doc = serde_json::from_value(value).unwrap();
    let checks: Policy = serde_json::from_value(additional()).unwrap();
    let ask = |request: Value, doc: &Document, policy: &Policy| {
        serde_json::from_value::<Query>(request)
            .unwrap()
            .run(doc, policy)
            .unwrap()["evidence"]
            .clone()
    };
    let motion = ask(json!({"op":"action","action":"lift"}), &doc, &checks);
    let renamed: Document = serde_json::from_str(
        &serde_json::to_string(&source())
            .unwrap()
            .replace("\"arm\"", "\"hinge\"")
            .replace("\"tip\":{", "\"finger\":{")
            .replace("\"part\":\"tip\"", "\"part\":\"finger\""),
    )
    .unwrap();
    let plan = ask(
        json!({"op":"action","action":"take","pattern":motion["pattern"]}),
        &renamed,
        &Policy::default(),
    );
    let rule = &plan["add_goals"]["rules"]["take.contact.0.card"];
    assert_eq!(rule["first"], "finger", "{plan}");
    assert_eq!(rule["second"], "hinge");
    assert_eq!(rule["action"], "take");
    assert_eq!(motion["source_goals"]["probe"]["kind"], "posed_ray");
}

#[test]
fn transferred_keys_upgrade_only_from_the_unchanged_expanded_target() {
    let target = source();
    let donor = source().edited("model", &[
        serde_json::from_value(json!({"op":"animate","part":"arm","action":"lift","beats_ms":[0,500],
           "track":{"kind":"angle","keys":[{"ms":0,"deg":0},{"ms":247,"deg":35},{"ms":500,"deg":0}]}})).unwrap()
    ]).unwrap();
    let plan = |d: &Document, request: Value| {
        serde_json::from_value::<Query>(request)
            .unwrap()
            .run(d, &Policy::default())
            .unwrap()["evidence"]
            .take()
    };
    let export = |d: &Document| plan(d, json!({"op":"action","action":"lift"}))["pattern"].take();
    let initial = plan(
        &target,
        json!({"op":"action","action":"lift","pattern":export(&donor)}),
    );
    let tmp = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let root = tmp.path();
    Index::create(root, &target, Policy::default()).unwrap();
    let commit = |doc: &Document, op: &str, proposal: &Value| {
        let rev = doc.revision().unwrap();
        let draft = Index::apply(
            root,
            &command(
                op,
                &rev,
                json!({"mode":"trial","changes":proposal["changes"]}),
            ),
        )
        .unwrap();
        assert_eq!(draft.candidate_revision, proposal["candidate_revision"]);
        Index::apply(
            root,
            &command(
                op,
                &rev,
                json!({"mode":"accept","candidate_revision":draft.candidate_revision}),
            ),
        )
        .unwrap();
        Index::open(root)
            .unwrap()
            .current(root)
            .unwrap()
            .source(root)
            .unwrap()
    };
    let first = commit(&target, "first", &initial);
    assert_eq!(
        first.action_provenance["lift"].source_revision.as_deref(),
        Some(donor.revision().unwrap().as_str())
    );
    let old = first.encode("model").unwrap().preview;
    let edit = |doc: &Document, angle: f32| {
        doc.edited("model",&[serde_json::from_value(
        json!({"op":"update_key","part":"arm","action":"lift","key":{"ms":247,"deg":angle}})).unwrap()]).unwrap()
    };
    let changed = edit(&donor, 50.);
    let upgrade = json!({"op":"action","action":"lift","upgrade":true,"pattern":export(&changed)});
    let proposed = plan(&first, upgrade.clone());
    assert_eq!(proposed["status"], "can_upgrade", "{proposed}");
    assert_eq!(proposed["updated_channels"][0]["target_part"], "arm");
    let overridden = edit(&first, 20.);
    let conflict = plan(&overridden, upgrade);
    assert_eq!(conflict["status"], "upgrade_diff_conflict");
    assert_eq!(conflict["can_confirm"], false);
    assert!(conflict.get("changes").is_none());
    let edits: Vec<_> = serde_json::from_value(proposed["changes"].clone()).unwrap();
    assert!(Policy::default()
        .trial(&overridden, &edits)
        .is_err_and(|e| e.contains("locally edited")));
    let current = commit(&first, "upgrade", &proposed);
    assert_eq!(
        current.actions["lift"].angle_at("model", "arm", 247),
        Some(50.)
    );
    assert_eq!(
        Document::read_source(root, &first.revision().unwrap())
            .unwrap()
            .encode("model")
            .unwrap()
            .preview,
        old
    );
    assert_eq!(
        plan(&current, json!({"op":"action","action":"lift"}))["representations"]["model"]
            ["status"],
        "playable"
    );
}

#[test]
fn translation_transfer_requires_matched_units_and_stays_on_the_surface() {
    let target = source();
    let mut req = json!({"op":"action","action":"lift","pattern":{"schema_version":2,
    "beats_ms":[0,400],"tracks":{"lever":{"selector":{"role":"pivot"},"reference_length":2,
    "units":"cm","track":{"kind":"trs","keys":[
        {"ms":0,"translation":[0,0,0],"rotation_quat":[0,0,0,1],"scale":[1,1,1]},
        {"ms":400,"translation":[0,2,0],"rotation_quat":[0,0,0,1],"scale":[1,1,1]}
    ]}}}}});
    let preview = |req: Value| {
        serde_json::from_value::<Query>(req)
            .unwrap()
            .run(&target, &Policy::default())
            .unwrap()["evidence"]
            .take()
    };
    assert_eq!(
        preview(req.clone())["conflicts"][0]["kind"],
        "unscaled_translation"
    );
    req["transfer_options"] = json!({"target_reference_lengths":{"arm":6},"target_units":"cm"});
    let result = preview(req.clone());
    assert_eq!(result["status"], "can_generate", "{result}");
    let edits: Vec<_> = serde_json::from_value(result["changes"].clone()).unwrap();
    let candidate = Policy::default().trial(&target, &edits).unwrap().candidate;
    let action = &candidate.actions["lift"];
    assert!(action.track("card", "arm").is_none());
    assert_eq!(
        serde_json::to_value(action.track("model", "arm")).unwrap()["keys"][1]["translation"][1],
        6.
    );
    assert_eq!(
        candidate.action_provenance["lift"].translation_scales["arm"],
        3.
    );
    req["pattern"]["tracks"]["lever"]["parent_role"] = json!("unknown");
    assert_eq!(
        preview(req.clone())["conflicts"][0]["kind"],
        "parent_role_mismatch"
    );
    req["pattern"]["schema_version"] = json!(99);
    assert_eq!(preview(req)["can_confirm"], false);
}
