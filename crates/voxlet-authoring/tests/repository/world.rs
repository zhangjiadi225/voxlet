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

#[test]
fn world_fork_migrates_saved_identity_and_verifies_its_record_on_accept() {
    let tmp = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let lib = tmp.path();
    let (doc, table) = super::flag_with_identity();
    let base = doc.revision().unwrap();
    let parent = lib.join("a");
    Index::create(&parent, &doc, Policy::default()).unwrap();
    Index::apply(
        &parent,
        &cmd(
            &base,
            "bind",
            json!({"mode":"save_identity","base_generation":1,"name":"edge","table":&table}),
        ),
    )
    .unwrap();
    let parent_before = Index::identity_bindings(&parent, None).unwrap();
    let cast: Cast = serde_json::from_value(json!({
        "id":"take",
        "assets":{"a":{"directory":"a","rep":"small"}},
        "actors":{"a":{"asset":"a","action":"wind","position":[0,0,0]}}
    }))
    .unwrap();
    cast.resolve(lib).unwrap().save(&lib.join("take")).unwrap();
    let trial = json!({
        "mode":"world_trial","scene":"take","operation_id":"windy",
        "base_revision":history(lib)["base_revision"],
        "asset_edits":{"a":serde_json::to_value(propose("", "", 1)).unwrap()["changes"]}
    });
    let draft = edit(lib, &trial).unwrap();
    let next = draft["asset_trials"]["a"]["revision"].as_str().unwrap();
    assert_ne!(next, base);
    let fork = lib.join(draft["asset_trials"]["a"]["directory"].as_str().unwrap());
    let migrated = Index::identity_bindings(&fork, None).unwrap();
    assert_eq!(migrated["revision"], next);
    assert_eq!(migrated["bindings"]["tables"]["edge"]["revision"], next);
    assert_eq!(
        migrated["bindings"]["tables"]["edge"]["links"],
        table["links"]
    );
    assert_eq!(migrated["bindings"]["pending"], json!({}));
    assert_eq!(
        Index::identity_bindings(&parent, None).unwrap(),
        parent_before
    );
    let snap_id = migrated["snapshot_id"].as_str().unwrap();
    let snap: Value =
        serde_json::from_slice(&fs::read(fork.join(format!("records/{snap_id}.json"))).unwrap())
            .unwrap();
    let record = fork.join(format!(
        "records/{}.json",
        snap["identity_record"].as_str().unwrap()
    ));
    let saved = fs::read(&record).unwrap();
    fs::remove_file(&record).unwrap();
    let before_accept = history(lib);
    assert!(edit(lib, &accept(&draft)).is_err());
    assert_eq!(history(lib), before_accept);
    fs::write(&record, saved).unwrap();
    let published = edit(lib, &accept(&draft)).unwrap();
    assert_eq!(published["scene_id"], draft["candidate_revision"]);
    assert_eq!(
        Index::identity_bindings(&parent, None).unwrap(),
        parent_before
    );
}

#[test]
fn world_identity_trial_requires_visual_review_before_retry_and_accept() {
    use voxlet_authoring::{
        identity::NamedTarget,
        repository::{Capture, ImageProof},
    };
    let tmp = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let lib = tmp.path();
    let (doc, table) = super::flag_with_identity();
    let base = doc.revision().unwrap();
    let parent = lib.join("a");
    Index::create(
        &parent,
        &doc,
        Policy {
            visual_review: true,
            ..Default::default()
        },
    )
    .unwrap();
    Index::apply(
        &parent,
        &cmd(
            &base,
            "bind",
            json!({"mode":"save_identity","base_generation":1,"name":"mark","table":&table}),
        ),
    )
    .unwrap();
    let parent_before = Index::identity_bindings(&parent, None).unwrap();
    let identity_id = parent_before["identity_id"].as_str().unwrap();
    assert_eq!(parent_before["generation"], 2);

    let cast: Cast = serde_json::from_value(json!({
        "id": "take",
        "assets": { "a": { "directory": "a", "rep": "small" } },
        "actors": {
            "left": { "asset": "a", "action": "wind", "position": [0, 0, 0] },
            "right": { "asset": "a", "action": "wind", "position": [8, 0, 0] }
        }
    }))
    .unwrap();
    cast.resolve(lib).unwrap().save(&lib.join("take")).unwrap();
    let original = history(lib);

    let trial = json!({
        "mode": "world_identity_trial",
        "scene": "take",
        "base_revision": original["base_revision"],
        "operation_id": "paint-left",
        "identity_edit": {
            "actor": "left",
            "scope": "actor",
            "base_generation": 2,
            "identity_id": identity_id,
            "target": { "name": "mark", "group": "edge" },
            "edit": { "kind": "paint", "rgb": [32, 180, 240] }
        }
    });

    // Visual review policy must gate the trial before any candidate or approval is published.
    let waiting = edit(lib, &trial).unwrap();
    assert_eq!(waiting["review_required"], true);
    assert!(waiting.get("candidate_revision").is_none());
    assert_eq!(waiting["actor"], "left");
    assert_eq!(waiting["scope"], "actor");
    let alias = waiting["asset"].as_str().unwrap();
    assert_ne!(alias, "a");
    assert_eq!(
        waiting["identity_summary"]["target"],
        json!({"name": "mark", "group": "edge"})
    );
    assert_eq!(waiting["identity_summary"]["changed_cells"], 1);
    assert_eq!(waiting["identity_summary"]["changed_particles"], 1);
    let member = &waiting["asset_trials"][alias];
    assert_eq!(member["review_required"], true);
    assert_eq!(history(lib), original);

    // Neither direct private-branch pinning nor unreviewed acceptance may skip review.
    let bypass = json!({
        "mode": "world_trial",
        "scene": "take",
        "base_revision": original["base_revision"],
        "assets": { "a": { "rep": "small", "directory": member["directory"], "revision": member["revision"] } }
    });
    assert!(edit(lib, &bypass).unwrap_err().contains("private branch"));
    assert_eq!(history(lib), original);

    let fork = lib.join(member["directory"].as_str().unwrap());
    let step = &member["review"];
    let approve = cmd(
        step["base_revision"].as_str().unwrap(),
        step["operation_id"].as_str().unwrap(),
        json!({"mode": "accept", "candidate_revision": member["revision"]}),
    );
    assert!(Index::apply(&fork, &approve)
        .unwrap_err()
        .contains("review"));
    assert!(!Index::open(&fork).unwrap().current(&fork).unwrap().approved);
    assert_eq!(edit(lib, &trial).unwrap(), waiting);
    assert_eq!(history(lib), original);

    // Complete ordinary visual review for every representation on the private fork.
    let index = Index::open(&fork).unwrap();
    let draft = index.draft(&fork, &approve.operation_id).unwrap();
    let draft_doc = draft.source(&fork).unwrap();
    let small_bundle = draft_doc.compile("small").unwrap().bundle;
    let png = voxlet_compiler::encode_pixel_card_png(&small_bundle.cards[0], &small_bundle.palette)
        .unwrap();
    let image_id = format!("{:016x}", voxlet_format::fnv1a_64(&png));
    let mut images = serde_json::Map::new();
    let mut first_proof_path = None;
    for (rep, artifact) in &draft.report.artifacts {
        let actor = if rep == "small" {
            small_bundle.actors[0].id.clone()
        } else {
            draft_doc.compile(rep).unwrap().bundle.actors[0].id.clone()
        };
        let capture: Capture = serde_json::from_value(json!({
            "actor": actor,
            "requested_clip": "wind",
            "actual_clip": "wind",
            "time_ms": 100,
            "view_rad": [0, 0],
            "target": [0, 0, 6],
            "ortho_height": 14.4,
            "size": [12, 12],
            "budget": 0,
            "allocations": []
        }))
        .unwrap();
        let path = ImageProof::file_path(artifact, &image_id, Some(&capture)).unwrap();
        fs::create_dir_all(fork.join(&path).parent().unwrap()).unwrap();
        fs::write(fork.join(&path), &png).unwrap();
        if first_proof_path.is_none() {
            first_proof_path = Some(path.clone());
        }
        images.insert(
            rep.clone(),
            json!([{"artifact": artifact, "path": path, "image_id": image_id, "capture": capture}]),
        );
    }
    let mut reviewed = serde_json::to_value(approve).unwrap();
    reviewed["review"] = json!({"reviewer": "unit test", "images": images});
    Index::apply(&fork, &serde_json::from_value(reviewed).unwrap()).unwrap();

    // Private fork now carries the exact named edit while world and parent stay untouched.
    let target: NamedTarget =
        serde_json::from_value(json!({"name": "mark", "group": "edge"})).unwrap();
    let fork_catalog = Index::identity_catalog(&fork, Some(&target)).unwrap();
    assert_eq!(
        fork_catalog["appearance"]["pixel_rgb"],
        json!([32, 180, 240])
    );
    assert_eq!(
        fork_catalog["appearance"]["surface_rgb"],
        json!([32, 180, 240])
    );
    assert_eq!(history(lib), original);

    // Retrying the same request yields a ready candidate; world_accept verifies proof integrity.
    let complete = edit(lib, &trial).unwrap();
    assert!(complete["candidate_revision"].is_string());
    assert_eq!(complete["actor"], "left");
    assert_eq!(complete["scope"], "actor");
    assert_eq!(complete["asset"], alias);
    assert_eq!(complete["identity_summary"], waiting["identity_summary"]);
    assert_eq!(complete["asset_trials"][alias]["review_required"], false);

    let proof_path = first_proof_path.unwrap();
    fs::write(fork.join(&proof_path), b"damaged capture").unwrap();
    assert!(edit(lib, &accept(&complete)).is_err());
    assert_eq!(history(lib)["scene_id"], original["scene_id"]);
    fs::write(fork.join(&proof_path), &png).unwrap();

    let saved = edit(lib, &accept(&complete)).unwrap();
    assert_eq!(saved["scene_id"], complete["candidate_revision"]);
    assert_eq!(saved["cast"]["actors"]["left"]["asset"], alias);
    assert_eq!(saved["cast"]["actors"]["right"]["asset"], "a");
    assert_eq!(
        saved["cast"]["assets"]["a"],
        original["cast"]["assets"]["a"]
    );
    assert_eq!(
        saved["cast"]["assets"][alias]["revision"],
        member["revision"]
    );
    assert_eq!(
        Index::identity_bindings(&parent, None).unwrap(),
        parent_before
    );
}
