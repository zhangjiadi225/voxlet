#![cfg(not(target_arch = "wasm32"))]
use serde_json::{json, Value};
use voxlet_authoring::{
    guard::{Policy, Status},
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
    use voxlet_authoring::query::Query;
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
