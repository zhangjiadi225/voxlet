use glam::{Vec3, Vec4};
use serde_json::{json, Value};
use voxlet_authoring::{
    guard::{Policy, Status},
    playback::{locate, Marker, Replay},
};
use voxlet_compiler::entity::{Document, Edit};

fn arm() -> Document {
    let dot = |z: i32| json!({"pos":[1,0,z],"normal":[0,-1,0],"radius":0.1});
    let points = |points: Value| json!({"material":{"rgb":[255,180,30]},"shape":{"kind":"points","points":points}});
    serde_json::from_value(json!({
        "schema_version":2,"entity_id":"hinge",
        "parts":{"fixed":{"role":"support"},"link":{"role":"lever","parent":"fixed","limits_deg":[-90,90]}},
        "actions":{"turn":{"beats_ms":[0,300,600,900,1200],"angles_deg":{"link":[0,90,0,-90,0]}}},
        "representations":{"shell":{"kind":"surface","spacing":0.2,"nodes":{
            "fixed":{"offset":[1,2,3],"patches":{"rim":points(json!({"join":dot(4)}))}},
            "link":{"offset":[0,0,6],"axis":[0,1,0],"anchors":{"end":[1,0,2]},
                "patches":{"sleeve":points(json!({"join":dot(-2),"bend":dot(0),"far":dot(2)}))}
            }
        }}}
    })).unwrap()
}

fn binding(part: &str, end: i32) -> Edit {
    serde_json::from_value(json!({"op":"bind","part":part,"binding":{
        "kind":"blend","start":[0,0,-2],"end":[0,0,end]
    }}))
    .unwrap()
}

fn point(name: &str) -> Marker {
    serde_json::from_value(
        json!({"part":"link","particle":{"kind":"point","patch":"sleeve","point_id":name}}),
    )
    .unwrap()
}

#[test]
fn particle_join_can_fail_even_while_the_pivot_is_correct() {
    let doc = arm();
    let rules:serde_json::Map<_,_>=[1,3].into_iter().map(|beat|(beat.to_string(),json!({
        "kind":"join","rep":"shell","action":"turn","beat":beat,"tolerance":0.001,
        "moving":point("join"),"reference":{"part":"fixed","particle":{"kind":"point","patch":"rim","point_id":"join"}}
    }))).collect();
    let policy: Policy = serde_json::from_value(json!({"rules":rules})).unwrap();
    let motion: Vec<_> =
        serde_json::from_value(json!([{"rep":"shell","ops":[binding("link",2)]}])).unwrap();
    let trial = policy.trial(&doc, &motion).unwrap();
    for before in trial.before.checks.values() {
        assert_eq!(before.status, Status::Fail, "{before:?}");
        assert!(before.evidence["distance"].as_f64().unwrap() > 3.);
    }
    assert!(trial.eligible, "{:?}", trial.after.checks);
    for after in trial.after.checks.values() {
        assert_eq!(after.status, Status::Pass);
        assert_eq!(after.evidence["from"]["influences"]["fixed"], 1.);
    }
    let doc = trial.candidate;
    let reverse: Vec<_> = serde_json::from_value(
        json!([{"rep":"shell","ops":[{"op":"bind","part":"link","binding":{"kind":"rigid"}}]}]),
    )
    .unwrap();
    let broken = policy.trial(&doc, &reverse).unwrap();
    assert!(!broken.eligible);
}

#[test]
fn actual_weights_follow_the_named_points_through_reordering_and_playback() {
    let doc = arm().edited("shell", &[binding("link", 2)]).unwrap();
    let product = doc.encode("shell").unwrap().decode().unwrap();
    let world = &product.bundle;
    assert!(world.bricks.is_empty() && world.cards.is_empty());
    let skin = world.surfels.iter().find_map(|s| s.skin.as_ref()).unwrap();
    assert_eq!(skin.joint_palette, [0, 1]);
    let mut replay = Replay::new(world);
    replay.play("hinge", "turn").unwrap();
    let mut frame = replay.at(300).unwrap();
    let at = |name| {
        locate(
            world,
            &product.locations,
            &frame,
            frame.actor("hinge").unwrap(),
            &point(name),
        )
        .unwrap()
    };
    let near = at("join");
    let mid = at("bend");
    let tip = at("far");
    let w = mid.influences.as_ref().unwrap()["link"];
    assert!((w - 0.5).abs() < 0.004);
    assert!(Vec3::from(near.position).distance(Vec3::new(2., 2., 7.)) < 0.001);
    assert!(Vec3::from(mid.position).distance(Vec3::new(2. - w, 2., 9. - w)) < 0.001);
    assert!(Vec3::from(tip.position).distance(Vec3::new(3., 2., 8.)) < 0.001);
    assert_eq!(tip.influences.unwrap()["link"], 1.);
    let draw = frame
        .frame
        .surfel_instances
        .iter()
        .find(|d| d.is_skinned)
        .unwrap();
    frame.frame.surfel_skin_matrices[draw.matrix_offset as usize][0][3] += 1.;
    let wrong = locate(
        world,
        &product.locations,
        &frame,
        frame.actor("hinge").unwrap(),
        &point("bend"),
    );
    assert!(wrong.unwrap_err().contains("wrong skin binding"));
}

#[test]
fn bindings_respect_locks_and_require_measurable_parent_influence() {
    let mut doc = arm();
    assert!(doc
        .edited("shell", &[binding("fixed", 2)])
        .unwrap_err()
        .contains("parent"));
    assert!(doc
        .edited("shell", &[binding("link", -2)])
        .unwrap_err()
        .contains("segment"));
    assert!(doc
        .edited("shell", &[binding("link", -1)])
        .unwrap_err()
        .contains("no particles"));
    doc.parts
        .get_mut("link")
        .unwrap()
        .locked
        .insert(voxlet_compiler::entity::Lock::Motion);
    assert!(doc
        .edited("shell", &[binding("link", 2)])
        .unwrap_err()
        .contains("locked"));
}

fn sleeve() -> Document {
    serde_json::from_value(json!({
        "schema_version":2,"entity_id":"fold",
        "parts":{"base":{"role":"support"},"tube":{"role":"link","parent":"base","limits_deg":[-90,90]}},
        "actions":{"turn":{"beats_ms":[0,300,600,900,1200],"angles_deg":{"tube":[0,90,0,-90,0]}}},
        "representations":{"shell":{"kind":"surface","spacing":0.05,"nodes":{
            "base":{"offset":[0,0,1]},
            "tube":{"offset":[0,0,3],"axis":[0,1,0],"binding":{"kind":"blend","start":[0,0,-2],"end":[0,0,2]},
                "patches":{"cover":{"material":{"rgb":[53,180,197]},"shape":{"kind":"revolve","profile":[[0.6,-3],[0.6,3]]}}}
            }
        }}}
    })).unwrap()
}

#[test]
fn each_progressive_sample_tracks_its_own_height_and_weight_after_resampling() {
    let doc = sleeve();
    let resample = serde_json::from_value(
        json!({"op":"resample","part":"tube","patch":"cover","spacing":0.041}),
    )
    .unwrap();
    let dense = doc.edited("shell", &[resample]).unwrap();
    let mut marker = None;
    for doc in [&doc, &dense] {
        let product = doc.encode("shell").unwrap().decode().unwrap();
        let world = &product.bundle;
        let asset = &world.surfels[0];
        let voxlet_compiler::entity::SourceMap::Surface { parts } = &product.locations else {
            panic!()
        };
        let map = &parts["tube"];
        assert!(asset.lod_levels.len() > 1);
        for (i, a) in map.points.iter().enumerate() {
            let z = a.uv[1] * 6. - 3.;
            let unpacked = asset.unpack_point(asset.points[i]);
            assert!((unpacked.pos[2] - z).abs() < 0.001);
            let t = ((z + 2.) / 4.).clamp(0., 1.);
            let expect = t * t * (3. - 2. * t);
            let skin = asset.unpack_skin_influence(i).unwrap();
            let child: f32 = skin
                .joints
                .iter()
                .zip(skin.weights)
                .filter(|(j, _)| **j == 1)
                .map(|(_, w)| w)
                .sum();
            assert!((child - expect).abs() < 0.004);
        }
        let mut replay = Replay::new(world);
        replay.play("fold", "turn").unwrap();
        let frame = replay.at(300).unwrap();
        let ramp = frame.frame.surfel_instances[0].weight_ramp;
        assert!(
            ramp.distance(Vec4::new(0., 0., 0.25, 0.5)) < 0.001,
            "{ramp}"
        );
        let mut changed = world.clone();
        let skin = changed.surfels[0].skin.as_mut().unwrap();
        // A single different joint assignment must invalidate the derivative.
        let weight = &mut skin.influences.last_mut().unwrap()[1];
        *weight = if *weight == 255 { 255 << 8 } else { 255 };
        let mut other = Replay::new(&changed);
        other.play("fold", "turn").unwrap();
        assert_eq!(
            other.at(300).unwrap().frame.surfel_instances[0].weight_ramp,
            Vec4::ZERO
        );
        let at = |m| {
            locate(
                world,
                &product.locations,
                &frame,
                frame.actor("fold").unwrap(),
                m,
            )
        };
        if let Some(m) = &marker {
            assert!(at(m).unwrap_err().contains("absent"));
        } else {
            let a = map
                .points
                .iter()
                .find(|a| (a.uv[1] - 0.5).abs() < 0.01)
                .unwrap();
            let m:Marker=serde_json::from_value(json!({"part":"tube","particle":{"kind":"sample","patch":"cover","section":0,"uv":a.uv}})).unwrap();
            assert_eq!(at(&m).unwrap().influences.unwrap().len(), 2);
            marker = Some(m);
        }
    }
}

#[test]
fn posed_disc_probes_cross_the_sleeve_at_both_extremes() {
    let cast:voxlet_authoring::scene::Cast=serde_json::from_value(json!({"id":"bench",
        "assets":{"piece":{"directory":"fixture","rep":"shell"}},
        "actors":{"arm":{"asset":"piece","action":"turn"}},
        "cameras":[{"id":"front","name":"Front","target":[0,0,4],"yaw_rad":0,"pitch_rad":0,"ortho_height_voxels":16}]
    })).unwrap();
    let scene = cast
        .compile_sources(&[("fixture".into(), sleeve())].into())
        .unwrap();
    for detail in ["full", "coarse"] {
        for (time, sign) in [(300, 1.), (900, -1.)] {
            let mut probes = serde_json::Map::new();
            // Expected centerline of a quarter turn. Sample in between the grid rings as well.
            for i in -20..=20 {
                let z = i as f32 / 10.;
                let t = (z + 2.) / 4.;
                let w = t * t * (3. - 2. * t);
                probes.insert(
                    i.to_string(),
                    json!({"kind":"ray","origin":[sign*z*w,-3.,4.+z*(1.-w)],"direction":[0,1,0]}),
                );
            }
            let result = scene
                .inspect(
                    &serde_json::from_value(
                        json!({"times_ms":[time],"probes":probes,"detail":detail}),
                    )
                    .unwrap(),
                )
                .unwrap();
            let missing: Vec<_> = result["samples"][0]["probes"]
                .as_object()
                .unwrap()
                .iter()
                .filter(|(_, v)| v["hit"]["patch"] != "cover")
                .map(|(k, _)| k)
                .collect();
            assert!(missing.is_empty(), "{time}/{detail}: {missing:?}");
        }
    }
}

#[test]
fn the_rest_hit_supplies_a_traceable_marker_without_guessing_a_point_number() {
    use voxlet_authoring::query::Query;
    let doc = arm().edited("shell", &[binding("link", 2)]).unwrap();
    let query = |req: Value| {
        serde_json::from_value::<Query>(req)
            .unwrap()
            .run(&doc, &Policy::default())
            .unwrap()["evidence"]
            .take()
    };
    let hit = query(json!({"op":"pick","rep":"shell","origin":[2,-3,9],"direction":[0,1,0]}));
    assert_eq!(hit["marker"]["particle"]["point_id"], "bend");
    let trace = query(
        json!({"op":"trace","rep":"shell","marker":hit["marker"],"action":"turn","times_ms":[0,300,600]}),
    );
    let samples = trace["samples"].as_array().unwrap();
    let at = |i: usize| &samples[i]["location"];
    assert_ne!(at(0)["position"], at(1)["position"]);
    assert_eq!(at(1)["influences"].as_object().unwrap().len(), 2);
    assert_eq!(at(0)["position"], at(2)["position"]);
}

#[test]
fn changing_a_parent_patch_keeps_the_childs_decoded_skin_identical() {
    use voxlet_compiler::entity::Compilation;
    let doc = arm().edited("shell", &[binding("link", 2)]).unwrap();
    let base = Compilation::new(&doc).unwrap();
    let op: Edit = serde_json::from_value(
        json!({"op":"move_patch","part":"fixed","patch":"rim","delta":[0,0,1]}),
    )
    .unwrap();
    let (next, warm) = base
        .edited(&doc, [("shell", std::slice::from_ref(&op))])
        .unwrap();
    assert_eq!(warm.work().reused_surface_parts["shell"], ["link"]);
    assert_eq!(
        warm.artifacts(),
        Compilation::new(&next).unwrap().artifacts()
    );
    let (next, bound) = warm
        .edited(
            &next,
            [("shell", std::slice::from_ref(&binding("link", 3)))],
        )
        .unwrap();
    assert_eq!(bound.work().rebuilt_surface_parts["shell"], ["link"]);
    assert_eq!(
        bound.artifacts(),
        Compilation::new(&next).unwrap().artifacts()
    );
}
