#![cfg(not(target_arch = "wasm32"))]
use serde_json::{json, Value};
use voxlet_authoring::{
    repository::Index,
    scene::{Cast, Scene, Selection},
};
use voxlet_compiler::{entity::Document, media::storage::ScratchDir};

fn fixture() -> Document {
    let panel = |offset: f32, color: u8| {
        json!({"offset":[offset,0,0],"axis":[0,0,1],
        "patches":{"p":{"material":{"rgb":[color,80,70]},"shape":{"kind":"plane","size":[2,2]}}}})
    };
    serde_json::from_value(json!({
        "schema_version":2,"entity_id":"tool",
        "parts":{"arm":{"role":"joint"},"cap":{"role":"cover","parent":"arm"},
            "lamp":{"role":"emitter","parent":"arm"},"pin":{"role":"fastener","parent":"lamp"}},
        "sockets":{"tip":{"parent":"arm","options":{"light":"lamp","cover":"cap"},"default":"cover"}},
        "actions":{"lift":{"beats_ms":[0,200],"angles_deg":{"arm":[0,90]}}},
        "representations":{"space":{"kind":"surface","spacing":0.5,"nodes":{
            "arm":panel(0.,120),"cap":panel(4.,90),"lamp":panel(4.,210),"pin":panel(3.,180)}},
            "front":{"kind":"pixels","canvas":[24,24],"palette":{"l":"#11ee22","c":"#445566"},
                "layers":[{"part":"arm","offset":[12,12],"frames":[["c"]]},
                {"part":"cap","offset":[4,0],"frames":[["c"]]},
                {"part":"lamp","offset":[4,0],"frames":[["l"]]},
                {"part":"pin","offset":[3,0],"frames":[["l"]]}]}}
    })).unwrap()
}

fn cast(rep: &str) -> Cast {
    serde_json::from_value(json!({"id":"line","assets":{"tool":{"rep":rep,"directory":"source"}},
        "actors":{"a":{"asset":"tool","position":[-30,0,0],"equipment":{"tip":"light"}},
            "b":{"asset":"tool","equipment":{"tip":null}},
            "c":{"asset":"tool","position":[30,0,0]},
            "d":{"asset":"tool","position":[60,0,0],"equipment":{"tip":"cover"}}},
        "cameras":[{"id":"front","name":"Front","target":[10,0,0],"yaw_rad":0,"pitch_rad":0,"ortho_height_voxels":128}]
    })).unwrap()
}

fn probes(rep: &str) -> Value {
    if rep == "front" {
        json!({
            "a":{"kind":"visibility","actor":"a","part":"lamp"},
            "b":{"kind":"visibility","actor":"b","part":"cap"},
            "c":{"kind":"visibility","actor":"c","part":"cap"},
            "d":{"kind":"visibility","actor":"d","part":"lamp"},
            "pin":{"kind":"visibility","actor":"b","part":"pin"}
        })
    } else {
        json!({
            "a":{"kind":"ray","origin":[-26,0,5],"direction":[0,0,-1]},
            "b":{"kind":"ray","origin":[4,0,5],"direction":[0,0,-1]},
            "c":{"kind":"ray","origin":[34,0,5],"direction":[0,0,-1]},
            "lift":{"kind":"ray","origin":[-30,4,5],"direction":[0,0,-1]}
        })
    }
}

#[test]
fn choices_are_per_actor_and_shared_across_reopens_and_action_changes() {
    let tmp = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let root = tmp.path();
    let doc = fixture();
    Index::create(&root.join("source"), &doc, Default::default()).unwrap();
    let library = [("source".into(), doc.clone())].into();
    for rep in ["front", "space"] {
        let mut scene = cast(rep).resolve(root).unwrap();
        let mut portable = cast(rep).compile_sources(&library).unwrap();
        let selection = Selection::Id { actor: "a".into() };
        for s in [&mut scene, &mut portable] {
            s.perform(&selection, "lift").unwrap();
            assert_eq!(s.world.rigs.len(), 3);
            assert_eq!(s.stage.fittings["c"].rig, s.stage.fittings["d"].rig);
            if rep == "front" {
                assert_eq!(s.world.cards.len(), 3);
                assert_eq!(s.maps.len(), 3);
            } else {
                assert_eq!(s.world.surfels.len(), 4);
                assert!(s.world.cards.is_empty() && s.world.bricks.is_empty());
                assert_eq!(s.maps.len(), 1);
            }
        }
        let output = root.join(rep);
        scene.save(&output).unwrap();
        let reopened = Scene::open(&output).unwrap();
        let request = serde_json::from_value(json!({"times_ms":[0,200],"probes":probes(rep),
            "selection":{"by":"id","actor":"a"},"markers":[{"part":"lamp"}]}))
        .unwrap();
        let result = reopened.inspect(&request).unwrap();
        let detached=reopened.inspect(&serde_json::from_value(json!({
            "probes":{"support":{"kind":"support","actor":"b","feet":[{"part":"pin"}],"floor_z":0,"tolerance":500}},
            "expect":{"support":{"kind":"supported"}}
        })).unwrap()).unwrap();
        assert_eq!(
            detached["samples"][0]["probes"]["support"]["status"],
            "unknown"
        );
        assert_eq!(detached["acceptance"]["passed"], false);
        assert_eq!(result, portable.inspect(&request).unwrap());
        assert_eq!(
            result["cast"]["actors"]["b"]["equipment"],
            json!({"tip":null})
        );
        assert_eq!(result["cast"]["actors"]["c"]["equipment"], json!({}));
        for sample in result["samples"].as_array().unwrap() {
            if rep == "front" {
                assert_eq!(sample["work"]["drawings_decoded"], 3);
            } else {
                let drawn: u64 = sample["actors"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|a| a["particle_draws"].as_u64().unwrap())
                    .sum();
                assert_eq!(sample["work"]["draws_posed"], drawn);
            }
        }
        let first = &result["samples"][0]["probes"];
        let last = &result["samples"][1]["probes"];
        if rep == "front" {
            for values in [first, last] {
                for (id, n) in [("a", 1), ("b", 0), ("c", 1), ("d", 0), ("pin", 0)] {
                    assert_eq!(values[id]["visible_in_frame"], n, "{values}");
                }
            }
        } else {
            assert_eq!(first["a"]["hit"]["part"], "lamp", "{first}");
            assert!(first["b"]["hit"].is_null());
            assert_eq!(first["c"]["hit"]["part"], "cap");
            assert_eq!(last["lift"]["hit"]["actor"], "a");
            assert!(last["a"]["hit"].is_null());
            assert_eq!(last["c"]["hit"]["part"], "cap");
        }
        assert_ne!(
            result["samples"][0]["actors"][0]["markers"],
            result["samples"][1]["actors"][0]["markers"]
        );
    }
    assert_eq!(fixture().revision().unwrap(), doc.revision().unwrap());
}

#[test]
fn reject_stale_options_unrelated_subtrees_and_unpinned_variant_sources() {
    let mut doc = fixture();
    doc.sockets
        .get_mut("tip")
        .unwrap()
        .options
        .insert("other".into(), "pin".into());
    assert!(doc.validate().is_err());
    let doc = fixture();
    let mut bad = cast("space");
    bad.actors
        .get_mut("a")
        .unwrap()
        .equipment
        .insert("tip".into(), Some("gone".into()));
    assert!(bad
        .compile_sources(&[("source".into(), doc.clone())].into())
        .is_err());
    let tmp = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let root = tmp.path().join("source");
    doc.build(&root, None).unwrap();
    let p = root.join(format!("sources/{}.json", doc.revision().unwrap()));
    let mut other = doc.clone();
    other.sockets.get_mut("tip").unwrap().default = None;
    std::fs::write(p, serde_json::to_vec(&other).unwrap()).unwrap();
    assert!(cast("front").resolve(tmp.path()).is_err());
    let mut default_only = cast("front");
    default_only.actors.retain(|id, _| id == "c" || id == "d");
    default_only.resolve(tmp.path()).unwrap();
}

#[test]
fn repeated_pose_assertions_bind_the_scene_and_reject_a_missing_or_wrong_hit() {
    use voxlet_authoring::portable::Request;
    let mut stage = cast("space");
    let inspection = json!({"times_ms":[0,100,200],"probes":probes("space"),"expect":{
        "a":{"kind":"hit","actor":"a","part":"lamp","patch":"p"},
        "b":{"kind":"clear"},"rest":{"kind":"clip","actor":"c","action":"__rest"}
    }});
    stage.acceptance = Some(serde_json::from_value(inspection.clone()).unwrap());
    let portable = |stage: &Cast| {
        serde_json::from_value::<Request>(
            json!({"op":"scene","sources":{"source":fixture()},"cast":stage}),
        )
        .unwrap()
        .run()
    };
    let out = portable(&stage).unwrap();
    assert_eq!(out.result["acceptance"]["scene_id"], out.result["scene_id"]);
    assert_eq!(
        out.result["acceptance"]["assessment"]["samples"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    let tmp = ScratchDir::new(&std::env::temp_dir()).unwrap();
    for (name, bytes) in out.files {
        std::fs::write(tmp.path().join(name), bytes).unwrap();
    }
    let scene = Scene::open(tmp.path()).unwrap();
    let mut partial = inspection.clone();
    partial["expect"]["missing"] = json!({"kind":"separated"});
    let check = scene
        .inspect(&serde_json::from_value(partial).unwrap())
        .unwrap();
    assert_eq!(check["acceptance"]["passed"], false);
    assert_eq!(
        check["acceptance"]["samples"][0]["checks"]["missing"],
        "unknown"
    );
    let file = tmp.path().join("cast.json");
    let mut stale: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    stale["acceptance"]["assessment"]["passed"] = json!(false);
    std::fs::write(&file, serde_json::to_vec(&stale).unwrap()).unwrap();
    assert!(Scene::open(tmp.path()).is_err());
    stage.actors.get_mut("a").unwrap().action = "lift".into();
    assert!(portable(&stage).err().unwrap().contains("acceptance"));
}

#[test]
fn scene_owns_framing_and_light_independent_of_alias_sorting() {
    let mut recipe = cast("front");
    recipe.cameras.clear();
    let mut extra = recipe.assets["tool"].clone();
    extra.rep = "space".into();
    recipe.assets.insert("zzz".into(), extra);
    recipe.actors.get_mut("d").unwrap().asset = "zzz".into();
    let library = [("source".into(), fixture())].into();
    let first = recipe.clone().compile_sources(&library).unwrap();
    let other = recipe.assets.remove("zzz").unwrap();
    recipe.assets.insert("aaa".into(), other);
    recipe.actors.get_mut("d").unwrap().asset = "aaa".into();
    let second = recipe.clone().compile_sources(&library).unwrap();
    assert_eq!(
        first.world.camera_presets[0].target,
        second.world.camera_presets[0].target
    );
    assert!(first.world.camera_presets[0].ortho_height_voxels > 90.);
    assert_eq!(
        serde_json::to_value(first.world.environment).unwrap(),
        serde_json::to_value(second.world.environment).unwrap()
    );
    recipe.environment =
        Some(serde_json::from_value(json!({"base_ground_z":0,"night_blend":0.4})).unwrap());
    let custom = recipe.compile_sources(&library).unwrap();
    assert_eq!(custom.world.environment.night_blend, 0.4);
}
