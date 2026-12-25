#![cfg(not(target_arch = "wasm32"))]
use serde_json::json;
use std::fs;
use voxlet_authoring::{
    guard::Policy,
    repository::Index,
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
        "schema_version":2,"entity_id":"hinge","license":"demo only",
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
