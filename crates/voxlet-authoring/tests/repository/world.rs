use super::{cmd, fs, json, propose, source, Index, Policy, ScratchDir};
use serde_json::Value;
use std::path::Path;
use voxlet_authoring::{
    repository::{catalog::Search, WorldEdit},
    scene::{Cast, Scene},
};

fn edit(lib: &Path, request: &Value) -> Result<Value, String> {
    serde_json::from_value::<WorldEdit>(request.clone())
        .unwrap()
        .apply(lib)
}

fn history(lib: &Path) -> Value {
    Scene::world_history(&lib.join("take")).unwrap()
}

fn setup(review: bool) -> (ScratchDir, Value) {
    let tmp = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let lib = tmp.path();
    let mut cast = json!({"id":"take","assets":{},"actors":{}});
    let mut trial = json!({"mode":"world_trial","scene":"take","operation_id":"windy",
        "actors":{"extra":{"asset":"a","position":[14,4,0]}},"asset_edits":{}});
    for (alias, dx) in [("a", 1), ("b", 2)] {
        let mut doc = source();
        doc.entity_id = format!("flag_{alias}");
        Index::create(
            &lib.join(alias),
            &doc,
            Policy {
                visual_review: review && alias == "b",
                ..Default::default()
            },
        )
        .unwrap();
        cast["assets"][alias] = json!({"directory":alias,"rep":"small"});
        cast["actors"][alias] = json!({"asset":alias,"action":"wind","position":[dx*4,0,0]});
        trial["asset_edits"][alias] =
            serde_json::to_value(propose("", "", dx)).unwrap()["changes"].clone();
    }
    let cast: Cast = serde_json::from_value(cast).unwrap();
    cast.resolve(lib).unwrap().save(&lib.join("take")).unwrap();
    trial["base_revision"] = history(lib)["base_revision"].clone();
    (tmp, trial)
}

fn accept(draft: &Value) -> Value {
    json!({"mode":"world_accept","scene":"take","base_revision":draft["base_revision"],
        "candidate_revision":draft["candidate_revision"]})
}

#[test]
fn second_asset_failure_cannot_publish_a_partial_edit_or_poison_a_retry() {
    let (tmp, trial) = setup(false);
    let lib = tmp.path();
    let initial = history(lib);
    let mut invalid = trial.clone();
    invalid["asset_edits"]["b"][0]["ops"][0]["part"] = json!("missing");
    assert!(edit(lib, &invalid).is_err());
    assert_eq!(initial, history(lib));
    assert_eq!(
        fs::read_dir(lib.join("take/.world-assets"))
            .unwrap()
            .count(),
        0
    );
    let draft = edit(lib, &trial).unwrap();
    assert_eq!(draft, edit(lib, &trial).unwrap());
    let mut conflicting = trial.clone();
    conflicting["actors"]["extra"]["position"][0] = json!(41);
    assert!(edit(lib, &conflicting).unwrap_err().contains("reused"));
    assert_eq!(Search::default().scan(lib).unwrap().matches.len(), 2);
    let before = history(lib);
    let member = &draft["asset_trials"]["b"];
    let path = lib.join(member["directory"].as_str().unwrap());
    let source = path.join(format!(
        "sources/{}.json",
        member["revision"].as_str().unwrap()
    ));
    let saved = fs::read(&source).unwrap();
    fs::write(&source, b"{}").unwrap();
    assert!(edit(lib, &accept(&draft)).is_err());
    assert_eq!(before, history(lib));
    fs::write(&source, saved).unwrap();
    let lock = fs::File::open(lib.join("b/.authoring.lock")).unwrap();
    lock.try_lock().unwrap();
    assert!(edit(lib, &accept(&draft)).is_err());
    assert_eq!(before, history(lib));
    drop(lock);
    let published = edit(lib, &accept(&draft)).unwrap();
    assert_eq!(published["scene_id"], draft["candidate_revision"]);
    assert_eq!(published["history"].as_array().unwrap().len(), 2);
    for alias in ["a", "b"] {
        assert_eq!(
            published["cast"]["assets"][alias]["revision"],
            draft["asset_trials"][alias]["revision"]
        );
        assert_eq!(
            Index::open(&lib.join(alias))
                .unwrap()
                .repository
                .history
                .len(),
            1
        );
    }
    assert!(edit(lib, &accept(&draft)).is_err());
    let restored = edit(
        lib,
        &json!({"mode":"world_restore","scene":"take","base_revision":published["base_revision"],
        "revision":initial["scene_id"]}),
    )
    .unwrap();
    assert_eq!(restored["cast"], initial["cast"]);
    assert_ne!(restored["base_revision"], initial["base_revision"]);
    assert!(edit(lib, &trial).is_err());
}

#[test]
fn retry_after_interrupted_publication_reuses_the_checked_forks() {
    let (tmp, trial) = setup(false);
    let lib = tmp.path();
    let original = history(lib);
    let draft = edit(lib, &trial).unwrap();
    // Lose the scene pointer as if the process stopped between immutable
    // directory publication and the first atomic replacement of world.json.
    let pointer = lib.join("take/world.json");
    fs::rename(&pointer, lib.join("staged.json")).unwrap();
    assert_eq!(history(lib), original);
    assert!(edit(lib, &accept(&draft)).is_err());
    assert_eq!(edit(lib, &trial).unwrap(), draft);
    let mut discard = accept(&draft);
    discard["mode"] = json!("world_discard");
    edit(lib, &discard).unwrap();
    assert_eq!(history(lib), original);
    assert!(edit(lib, &accept(&draft)).is_err());
    let fresh = edit(lib, &trial).unwrap();
    let published = edit(lib, &accept(&fresh)).unwrap();
    assert_eq!(history(lib), published);
}

#[test]
fn published_branch_can_advance_without_repinning_its_siblings() {
    let (tmp, trial) = setup(false);
    let lib = tmp.path();
    let batch = edit(lib, &trial).unwrap();
    let published = edit(lib, &accept(&batch)).unwrap();
    let mut pin = published["cast"]["assets"]["a"].clone();
    let project = lib.join(pin["directory"].as_str().unwrap());
    let base = pin["revision"].as_str().unwrap();
    let next = Index::apply(&project, &propose(base, "advance", 1)).unwrap();
    Index::apply(
        &project,
        &cmd(
            base,
            "advance",
            json!({"mode":"accept","candidate_revision":next.candidate_revision}),
        ),
    )
    .unwrap();
    assert_eq!(history(lib), published);
    pin["revision"] = json!(next.candidate_revision);
    let repin = json!({"mode":"world_trial", "scene":"take", "base_revision":published["base_revision"],
        "assets":{"a":pin}});
    let draft = edit(lib, &repin).unwrap();
    let saved = edit(lib, &accept(&draft)).unwrap();
    assert_eq!(saved["cast"]["assets"]["a"], pin);
    assert_eq!(
        saved["cast"]["assets"]["b"],
        published["cast"]["assets"]["b"]
    );
}

#[test]
fn source_restored_to_same_bytes_cannot_approve_a_stale_world_batch() {
    let (tmp, trial) = setup(false);
    let lib = tmp.path();
    let draft = edit(lib, &trial).unwrap();
    let before = history(lib);
    let rev = before["cast"]["assets"]["b"]["revision"].as_str().unwrap();
    Index::apply(
        &lib.join("b"),
        &cmd(rev, "restore", json!({"mode":"restore","revision":rev})),
    )
    .unwrap();
    assert!(edit(lib, &accept(&draft)).unwrap_err().contains("stale"));
    assert_eq!(before, history(lib));
}

#[test]
fn pending_review_blocks_the_whole_world_including_actor_placements() {
    use voxlet_authoring::repository::{Capture, ImageProof};
    let (tmp, trial) = setup(true);
    let lib = tmp.path();
    let original = history(lib);
    let waiting = edit(lib, &trial).unwrap();
    assert_eq!(waiting["review_required"], true);
    assert_eq!(waiting["asset_trials"]["a"]["review_required"], false);
    assert_eq!(waiting["asset_trials"]["b"]["review_required"], true);
    assert!(waiting.get("candidate_revision").is_none());
    let ready = &waiting["asset_trials"]["a"];
    let partial = json!({"mode":"world_trial", "scene":"take","base_revision":original["base_revision"],
        "assets":{"a":{"rep":"small","directory":ready["directory"],"revision":ready["revision"]}}});
    assert!(edit(lib, &partial).unwrap_err().contains("private branch"));
    assert_eq!(history(lib), original);
    let member = &waiting["asset_trials"]["b"];
    let project = lib.join(member["directory"].as_str().unwrap());
    let step = &member["review"];
    let approve = cmd(
        step["base_revision"].as_str().unwrap(),
        step["operation_id"].as_str().unwrap(),
        json!({"mode":"accept","candidate_revision":member["revision"]}),
    );
    assert!(Index::apply(&project, &approve)
        .unwrap_err()
        .contains("review"));
    assert_eq!(edit(lib, &trial).unwrap(), waiting);
    assert_eq!(history(lib), original);
    let index = Index::open(&project).unwrap();
    let draft = index.draft(&project, &approve.operation_id).unwrap();
    let artifact = &draft.report.artifacts["small"];
    let bundle = draft
        .source(&project)
        .unwrap()
        .compile("small")
        .unwrap()
        .bundle;
    let png = voxlet_compiler::encode_pixel_card_png(&bundle.cards[0], &bundle.palette).unwrap();
    let capture: Capture = serde_json::from_value(json!({
        "actor":bundle.actors[0].id, "requested_clip":"wind","actual_clip":"wind",
        "time_ms":100,"view_rad":[0,0],"target":[0,0,6],"ortho_height":14.4,
        "size":[12,12],"budget":0,"allocations":[]
    }))
    .unwrap();
    let image_id = format!("{:016x}", voxlet_format::fnv1a_64(&png));
    let path = ImageProof::file_path(artifact, &image_id, Some(&capture)).unwrap();
    fs::create_dir_all(project.join(&path).parent().unwrap()).unwrap();
    fs::write(project.join(&path), &png).unwrap();
    let mut reviewed = serde_json::to_value(approve).unwrap();
    reviewed["review"] = json!({"reviewer":"unit test","images":{"small":[
        {"artifact":artifact,"path":path,"image_id":image_id,"capture":capture}
    ]}});
    Index::apply(&project, &serde_json::from_value(reviewed).unwrap()).unwrap();
    assert_eq!(history(lib), original);
    let complete = edit(lib, &trial).unwrap();
    assert!(complete["candidate_revision"].is_string());
    fs::write(project.join(&path), b"damaged capture").unwrap();
    assert!(edit(lib, &accept(&complete)).is_err());
    assert_eq!(history(lib)["scene_id"], original["scene_id"]);
    fs::write(project.join(&path), png).unwrap();
    let saved = edit(lib, &accept(&complete)).unwrap();
    assert!(saved["cast"]["actors"]["extra"].is_object());
}

#[test]
fn interaction_edits_travel_with_the_batch_and_remove_dangling_links() {
    let (tmp, mut trial) = setup(false);
    let lib = tmp.path();
    trial["interactions"] =
        json!({"follows":[{"source":{"actor":"a","offset":[1,0,0]},"target":{"actor":"extra"}}]});
    let draft = edit(lib, &trial).unwrap();
    let saved = edit(lib, &accept(&draft)).unwrap();
    let open = || {
        Scene::open(&lib.join("take"))
            .unwrap()
            .world
            .environment
            .interactions
    };
    assert!(open().references("extra"));
    let remove = json!({"mode":"world_trial","base_revision":saved["base_revision"],"scene":"take","remove_actors":["extra"]});
    let draft = edit(lib, &remove).unwrap();
    let saved = edit(lib, &accept(&draft)).unwrap();
    assert!(open().is_empty());
    assert!(saved["cast"]["actors"].get("extra").is_none());
    let invalid = json!({"mode":"world_trial","scene":"take","base_revision":saved["base_revision"],
        "interactions":trial["interactions"]});
    assert!(edit(lib, &invalid).is_err());
    assert_eq!(history(lib), saved);
}
