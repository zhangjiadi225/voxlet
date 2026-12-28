#![cfg(not(target_arch = "wasm32"))]
use serde_json::json;
use std::fs;
use voxlet_authoring::{
    guard::Policy,
    repository::{Index, ScenePreview, SceneView},
    scene::{Cast, Scene, Selection},
};
use voxlet_compiler::{entity::Document, media::storage::ScratchDir};

fn recipe(rep: &str) -> Cast {
    serde_json::from_value(json!({
        "id":"take","assets":{"unit":{"directory":"unit","rep":rep}},
        "actors":{"a":{"asset":"unit","position":[60,0,0]},"b":{"asset":"unit","position":[-60,0,0]}},
        "cameras":[{"id":"a","name":"A","target":[0,0,5],"yaw_rad":0,"pitch_rad":0,"ortho_height_voxels":150},
        {"id":"b","name":"B","target":[0,0,5],"yaw_rad":std::f32::consts::PI,"pitch_rad":0,"ortho_height_voxels":150}]
    })).unwrap()
}

fn source() -> Document {
    serde_json::from_value(json!({
        "schema_version":5,"entity_id":"hinge","license":"demo only",
        "parts":{"lever":{"role":"arm","limits_deg":[-90,90]}},
        "actions":{"swing":{"beats_ms":[0,150,300],"angles_deg":{"lever":[0,45,0]}}},
        "representations":{
          "ink":{"kind":"pixels","canvas":[16,16],"palette":{"x":"#ddef42"},
            "layers":[{"part":"lever","offset":[8,8],"frames":[["xx","xx","xx"]],"anchors":{"end":[1,3]}}]},
          "solid":{"kind":"surface","spacing":0.5,"nodes":{"lever":{"axis":[0,1,0],"anchors":{"end":[0,0,3]},
            "patches":{"rod":{"center":[0,0,1.5],"material":{"rgb":[221,239,66]},"shape":{"kind":"box","size":[1,1,3]}}}}}}}
    })).unwrap()
}

#[test]
fn pin_once_then_reopen_two_independent_actors_after_moving_the_scene() {
    let scratch = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let root = scratch.path();
    let doc = source();
    Index::create(&root.join("unit"), &doc, Policy::default()).unwrap();
    fs::rename(root.join("unit/sources"), root.join("missing")).unwrap();
    for rep in ["ink", "solid"] {
        let mut scene = recipe(rep).resolve(root).unwrap();
        let left = |view: &str| Selection::Leftmost {
            camera: view.into(),
            asset: None,
        };
        assert!(scene.perform(&left("a"), "typo").is_err());
        assert_eq!(scene.perform(&left("a"), "swing").unwrap(), "b");
        assert_eq!(scene.select(&left("b")).unwrap(), "a");
        assert_eq!(scene.stage.sources["unit"].license, "demo only");
        assert_eq!(
            scene.stage.cast.assets["unit"].revision,
            Some(doc.revision().unwrap())
        );
        assert_eq!(scene.world.rigs.len(), 1);
        assert_eq!(scene.world.cards.len() + scene.world.surfels.len(), 1);
        let out = root.join(rep);
        scene.save(&out).unwrap();
        let moved = root.join(format!("{rep}-copy"));
        fs::rename(&out, &moved).unwrap();
        let reopened = Scene::open(&moved).unwrap();
        let samples = reopened
            .inspect(
                &serde_json::from_value(
                    json!({"markers":[{"part":"lever","anchor":"end"}],"times_ms":[0,150]}),
                )
                .unwrap(),
            )
            .unwrap();
        let at = |i: usize, a: usize| {
            samples["samples"][i]["actors"][a]["markers"][0]["location"]["position"].clone()
        };
        assert_eq!(at(0, 0), at(1, 0));
        assert_ne!(at(0, 1), at(1, 1));
        assert_eq!(at(1, 1), at(3, 1));
        fs::write(moved.join("locations.json"), "{}").unwrap();
        assert!(Scene::open(&moved).is_err());
    }
}

#[test]
fn pending_preview_replaces_one_shared_instance_without_publishing_or_retargeting() {
    let scratch = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let library = scratch.path();
    let project = library.join("unit");
    let source = source();
    let base = source.revision().unwrap();
    Index::create(&project, &source, Policy::default()).unwrap();
    let mut cast = recipe("solid");
    for actor in cast.actors.values_mut() {
        actor.action = "swing".into();
    }
    let dir = library.join("take");
    let scene_id = cast.resolve(library).unwrap().save(&dir).unwrap();
    let baseline = SceneView::open(&dir, None).unwrap();
    assert_eq!(baseline.base_scene_id, scene_id);
    let target = baseline
        .scene()
        .select(&Selection::Leftmost {
            camera: "a".into(),
            asset: None,
        })
        .unwrap();
    assert_eq!(target, "b");
    let apply = |id: &str, mut request: serde_json::Value| {
        request["operation_id"] = json!(id);
        request["base_revision"] = json!(base);
        Index::apply(&project, &serde_json::from_value(request).unwrap()).unwrap()
    };
    let trial = json!({"mode":"trial","changes":[{"rep":"solid","ops":[{
        "op":"update_key","part":"lever","local":true,"action":"swing","key":{"ms":150,"deg":20}
    }]}]});
    let draft = apply("smaller", trial.clone());
    let mut preview = ScenePreview {
        scene: "take".into(),
        scene_id,
        actor: target,
        operation_id: "smaller".into(),
        candidate_revision: draft.candidate_revision,
    };
    let read = |request: &ScenePreview| SceneView::open(library, Some(request));
    let observe = |view: &SceneView| {
        let inspection = serde_json::from_value(json!({
            "views":["a","b"], "times_ms":[0,150], "markers":[{"part":"lever","anchor":"end"}]
        }))
        .unwrap();
        view.inspect(Some(inspection)).unwrap()
    };
    let index_bytes = || fs::read(project.join("entity-build.json")).unwrap();
    let unchanged = index_bytes();
    let before = observe(&baseline);
    let pending = read(&preview).unwrap();
    let after = observe(&pending);
    for (camera, expected) in [("a", "b"), ("b", "a")] {
        let inspection = serde_json::from_value(json!({
            "selection":{"by":"leftmost","camera":camera,"asset":"unit"},
            "markers":[{"part":"lever","anchor":"end"}]
        }))
        .unwrap();
        let selected = pending.inspect(Some(inspection)).unwrap();
        assert_eq!(selected["selected"], expected);
    }
    for i in [1, 3] {
        let old = &before["samples"][i]["actors"];
        let new = &after["samples"][i]["actors"];
        assert_eq!(old[0], new[0]);
        assert_eq!(new[1]["actor"], "b");
        assert_ne!(old[1]["markers"], new[1]["markers"]);
    }
    assert_eq!(after["sources"]["unit"]["revision"], base);
    assert_eq!(
        after["sources"]["unit.draft"]["revision"],
        preview.candidate_revision
    );
    assert_eq!(index_bytes(), unchanged);
    assert_eq!(observe(&SceneView::open(&dir, None).unwrap()), before);

    preview.scene = "../take".into();
    assert!(read(&preview).is_err());
    preview.scene = "take".into();
    preview.scene_id.push('x');
    assert!(read(&preview).is_err());
    preview.scene_id.pop();
    preview.candidate_revision.push('x');
    assert!(read(&preview).is_err());
    preview.candidate_revision.pop();
    apply("smaller", json!({"mode":"discard"}));
    assert!(read(&preview).is_err());
    preview.operation_id = "again".into();
    apply("again", trial);
    assert!(read(&preview).is_ok());
    // A restore can supersede the draft even when the source ID is unchanged.
    apply("reset", json!({"mode":"restore","revision":base}));
    assert!(read(&preview).is_err());
}

#[test]
fn solo_preview_keeps_the_fitted_camera_and_requires_the_base_artifact() {
    let scratch = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let library = scratch.path();
    let project = library.join("unit");
    let index = Index::create(&project, &source(), Policy::default()).unwrap();
    let original = index.current(&project).unwrap();
    let mut cast = recipe("solid");
    cast.actors.remove("a");
    cast.cameras.clear();
    cast.actors.get_mut("b").unwrap().action = "swing".into();
    let saved = library.join("solo");
    let scene_id = cast.resolve(library).unwrap().save(&saved).unwrap();
    let original_camera = Scene::open(&saved).unwrap().world.camera_presets;
    let request = serde_json::from_value(json!({
        "mode":"trial","base_revision":original.report.revision,"operation_id":"solo-change",
        "changes":[{"rep":"solid","ops":[{
            "op":"update_key","part":"lever","local":true,"action":"swing","key":{"ms":150,"deg":25}
        }]}]
    }))
    .unwrap();
    let draft = Index::apply(&project, &request).unwrap();
    let preview = ScenePreview {
        scene: "solo".into(),
        scene_id,
        actor: "b".into(),
        operation_id: request.operation_id,
        candidate_revision: draft.candidate_revision,
    };
    let view = SceneView::open(library, Some(&preview)).unwrap();
    assert_eq!(
        json!(view.scene().world.camera_presets),
        json!(original_camera)
    );
    assert_eq!(view.scene().stage.cast.actors["b"].asset, "unit");
    let path = &original.build.representations["solid"].vxc_path;
    fs::remove_file(project.join(path)).unwrap();
    assert!(SceneView::open(library, Some(&preview)).is_err());
    // Archived scenes are self-contained even if a source is no longer present.
    assert!(SceneView::open(&saved, None).is_ok());
}

#[test]
fn stale_revision_traversal_and_tied_screen_positions_are_explicit_errors() {
    let dir = ScratchDir::new(&std::env::temp_dir()).unwrap();
    Index::create(&dir.path().join("unit"), &source(), Policy::default()).unwrap();
    let mut cast = recipe("solid");
    cast.assets.get_mut("unit").unwrap().revision = Some("stale".into());
    assert!(cast.resolve(dir.path()).is_err());
    let mut cast = recipe("ink");
    cast.assets.get_mut("unit").unwrap().directory = "../unit".into();
    assert!(cast.resolve(dir.path()).is_err());
    let mut cast = recipe("ink");
    cast.actors.get_mut("b").unwrap().position = [60., 10., 0.];
    let scene = cast.resolve(dir.path()).unwrap();
    assert!(scene
        .select(&Selection::Leftmost {
            camera: "a".into(),
            asset: None
        })
        .is_err());
}

fn portable(request: serde_json::Value) -> Result<voxlet_authoring::portable::Output, String> {
    serde_json::from_value::<voxlet_authoring::portable::Request>(request)
        .unwrap()
        .run()
}

#[test]
fn portable_entity_and_scene_files_match_native_publication() {
    let scratch = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let root = scratch.path();
    let doc = source();
    let unit = root.join("unit");
    let native = doc.build(&unit, None).unwrap();
    let output = portable(json!({"op":"build","source":doc})).unwrap();
    assert_eq!(output.result, json!(native));
    assert_eq!(output.files.len(), 8);
    for (path, bytes) in output.files {
        assert_eq!(fs::read(unit.join(&path)).unwrap(), bytes, "{path}");
    }
    for rep in ["ink", "solid"] {
        let inspect = json!({"times_ms":[0,150,300],"selection":{"by":"id","actor":"b"},
            "markers":[{"part":"lever","anchor":"end"}]});
        let args = json!({"op":"scene","cast":recipe(rep),"sources":{"unit":doc},
            "perform":{"selection":{"by":"leftmost","camera":"a"},"action":"swing"},"inspection":inspect});
        let output = portable(args.clone()).unwrap();
        assert_eq!(output.result["selected"], "b");
        let stage = root.join(rep);
        fs::create_dir(&stage).unwrap();
        for (name, bytes) in output.files {
            fs::write(stage.join(name), bytes).unwrap();
        }
        let reopened = Scene::open(&stage).unwrap();
        assert_eq!(
            reopened
                .inspect(&serde_json::from_value(inspect).unwrap())
                .unwrap(),
            output.result["inspection"]
        );
        assert_eq!(
            reopened.stage.sources["unit"].revision,
            doc.revision().unwrap()
        );
        let mut stale = args;
        stale["cast"]["assets"]["unit"]["revision"] = json!("stale");
        assert!(portable(stale).err().unwrap().contains("revision"));
    }
}

#[test]
fn portable_edits_require_policy_and_return_a_separate_inspectable_candidate() {
    let source = source();
    let request = json!({"op":"trial","source":source,"policy":{"visual_review":true,"rules":{}},
        "changes":[{"rep":"ink","ops":[{"op":"shift_layer","part":"lever","action":"swing","beat":1,"delta_px":[1,0]}]}]});
    let output = portable(request.clone()).unwrap();
    assert!(output.files.is_empty());
    assert_eq!(output.result["requires_visual_review"], true);
    let trial = &output.result["trial"];
    assert_eq!(trial["before"]["revision"], source.revision().unwrap());
    let edited: Document = serde_json::from_value(output.result["candidate"].clone()).unwrap();
    assert_eq!(trial["after"]["revision"], edited.revision().unwrap());
    assert_ne!(edited.revision().unwrap(), source.revision().unwrap());
    let mut missing = request;
    missing.as_object_mut().unwrap().remove("policy");
    assert!(serde_json::from_value::<voxlet_authoring::portable::Request>(missing).is_err());
}

#[test]
fn rejected_opening_action_preserves_the_cast_and_playback_phase() {
    let mut doc = json!(source());
    doc["actions"]["swing"]["appearance_tracks"] = json!({"solid":{"lever":{
        "visibility":[{"ms":0,"visible":false},{"ms":150,"visible":true}]
    }}});
    let mut cast = json!(recipe("solid"));
    cast["actors"]["a"]["action"] = json!("swing");
    cast["actors"]["a"]["phase_ms"] = json!(150);
    cast["sites"] = json!({"handle":{"actor":"a","uses":["lift"],"marker":{"part":"lever"}}});
    let mut scene = serde_json::from_value::<Cast>(cast)
        .unwrap()
        .compile_sources(&[("unit".into(), serde_json::from_value(doc).unwrap())].into())
        .unwrap();
    let before = scene.inspect(&Default::default()).unwrap();
    let actor = Selection::Id { actor: "a".into() };
    let error = scene.perform(&actor, "swing").unwrap_err();
    assert!(error.contains("handle"), "{error}");
    assert_eq!(scene.inspect(&Default::default()).unwrap(), before);
}

#[test]
fn portable_site_inspection_uses_the_same_sample_as_markers() {
    for rep in ["ink", "solid"] {
        let mut cast = json!(recipe(rep));
        let marker = json!({"part":"lever","anchor":"end"});
        cast["actors"]["a"]["action"] = json!("swing");
        cast["sites"] = json!({"handle":{"actor":"a","uses":["lift"],"marker":marker}});
        let output = portable(json!({"op":"scene","cast":cast,"sources":{"unit":source()},
            "inspection":{"markers":[marker],"times_ms":[0,150],"views":["a"],
                "site_filter":{"near":"b","purpose":"lift","available_only":true}}}))
        .unwrap();
        let samples = output.result["inspection"]["samples"].as_array().unwrap();
        assert_eq!(samples.len(), 2);
        for sample in samples {
            let site = &sample["site_query"]["sites"][0];
            assert_eq!(site["id"], "handle");
            assert_eq!(site["world"], sample["actors"][0]["markers"][0]["world"]);
        }
    }
}
