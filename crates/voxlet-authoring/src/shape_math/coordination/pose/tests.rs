use super::*;
use crate::playback::{locate, Replay};
use serde_json::json;
use voxlet_compiler::{entity::AUTHORING_VERSION, pipelines::sprite::parts::PngTile};
use voxlet_sim::packet::HostPacket;

fn assembly() -> Document {
    let tile = PngTile::from_rgba(1, 1, &[25, 80, 110, 255], [16, 16]).unwrap();
    let scalar = json!({"kind":"scalar","default_value":0,"min":0,"max":1});
    let rotation = |part: &str, param: &str| {
        json!({
            "scope":"actor_pose","input":{"kind":"param","param":param},
            "target":{"kind":"bone_angle","part":part,"axis":[0,0,1]},
            "samples":[{"input":0,"value":{"kind":"scalar","value":0}},
                       {"input":1,"value":{"kind":"scalar","value":90}}]
        })
    };
    let joint = json!({
        "offset":[4,0,0],"anchors":{"end":[2,0,0]},
        "binding":{"kind":"blend","start":[0,0,0],"end":[2,0,0]},
        "patches":{"strip":{"material":{"rgb":[10,20,30]},
            "shape":{"kind":"points","points":{
                "center":{"pos":[1,0,0],"radius":0.45,"normal":[0,0,1]},
                "edge":{"pos":[2,0,0],"radius":0.45,"normal":[0,0,1]}
            }}}}
    });
    serde_json::from_value(json!({
        "schema_version":AUTHORING_VERSION,"entity_id":"mechanism",
        "parts":{"base":{"role":"pivot"},"arm":{"parent":"base","role":"link"}},
        "params":{"turn":scalar,"hinge":scalar,"bulge":scalar},
        "drivers":{
            "parent_turn":rotation("base","turn"),"arm_turn":rotation("arm","hinge"),
            "expand":{"scope":"actor_shared","rep":"solid","input":{"kind":"param","param":"bulge"},
                "target":{"kind":"morph_weight","part":"arm","target":"out"},
                "samples":[{"input":0,"value":{"kind":"scalar","value":0}},
                           {"input":1,"value":{"kind":"scalar","value":1}}]}
        },
        "actions":{
            "cycle":{"beats_ms":[0,200,400],"looped":true,
                "param_tracks":{"turn":[{"ms":0,"value":0},{"ms":200,"value":0.5},{"ms":400,"value":0}]}},
            "fold":{"beats_ms":[0,400]}
        },
        "representations":{
            "solid":{"kind":"surface","spacing":0.5,"nodes":{"base":{},"arm":joint},
                "morph_targets":{"out":{"base_geometry_revision":"seed","part":"arm","deltas":[
                    {"address":{"kind":"named","patch":"strip","point_id":"center"},"pos_delta":[0,0,2]}
                ]}}},
            "art":{"kind":"pixels","canvas":[32,32],"live":{"tiles":{"dot":tile},"layers":[
                {"part":"base","pivot":[16,16],"frames":["dot"]},
                {"part":"arm","pivot":[20,16],"anchors":{"end":[24,16]},"frames":["dot"],
                 "keys":{"fold":[{},{"hidden":true}]}}
            ]}}
        }
    })).unwrap()
}

fn axes() -> Vec<String> {
    ["turn", "hinge", "bulge", "sheet_only"]
        .map(String::from)
        .to_vec()
}

#[test]
fn all_inputs_reach_one_skinned_and_morphed_pose_before_sampling() {
    let doc = assembly();
    let product = doc.compile("solid").unwrap();
    let group: Group = serde_json::from_value(json!({
        "rep":"solid","action":"cycle","markers":{
            "pivot":{"part":"base"},"end":{"part":"arm","anchor":"end"},
            "p":{"part":"arm","particle":{"kind":"point","patch":"strip","point_id":"center"}},
            "missing":{"part":"arm","particle":{"kind":"point","patch":"strip","point_id":"gone"}}
        }
    }))
    .unwrap();
    let mut worlds = Worlds::default();
    let mut p = prepare(&group, &axes(), &doc, &product, &[200, 400], &mut worlds).unwrap();
    assert_eq!(p.used(), ["turn", "hinge", "bulge"]);
    let q = [0.75, 0.5, 1., 0.];
    let at = p.observe(0, Some(&q), &mut worlds).unwrap();
    assert_eq!(at.camera_yaw_rad, product.bundle.camera_presets[0].yaw_rad);
    assert_eq!(at.base_camera_yaw_rad, at.camera_yaw_rad);
    assert!(at.points["missing"].is_none());
    assert_eq!(at.missing["missing"], "particle_absent_or_erased");
    assert!((at.points["p"].unwrap()[2] - 2.).abs() < 1e-4);
    let actor = &product.bundle.actors[0].id;
    let mut replay = Replay::new(&product.bundle);
    replay.play(actor, "cycle").unwrap();
    for (name, value) in p.used().into_iter().zip(q) {
        replay
            .sim
            .try_apply_packet(HostPacket::SetAgentParam {
                actor_id: actor.clone(),
                name,
                value,
            })
            .unwrap();
    }
    let frame = replay.at(200).unwrap();
    for id in ["pivot", "end", "p"] {
        let location = locate(
            &product.bundle,
            &product.locations,
            &frame,
            frame.actor(actor).unwrap(),
            &group.markers[id],
        )
        .unwrap();
        assert_eq!(at.points[id], Some(location.position.map(f64::from)));
    }
    let reference = p.observe(0, None, &mut worlds).unwrap();
    assert_eq!(
        reference.parameters["turn"].source,
        ParamValueSource::ActionTrack
    );
    assert_eq!(reference.parameters["turn"].value, 0.5);
    assert_eq!(
        reference.parameters["bulge"].source,
        ParamValueSource::Default
    );
    assert_ne!(reference.points["p"], at.points["p"]);
    let seam = p.observe(1, None, &mut worlds).unwrap();
    assert_eq!(seam.sampled_ms, 0.);
    assert_eq!(seam.parameters["turn"].value, 0.);
}

#[test]
fn shared_live_views_reseek_clear_controls_and_preserve_pixel_registration() {
    let doc = assembly();
    let product = doc.compile("art").unwrap();
    let mut group: Group = serde_json::from_value(json!({
        "rep":"art","action":"cycle","canvas":"front",
        "camera":{"size":[32,32],"yaw_deg":0,"pitch_deg":0,"target":[0,0,16],"ortho_height":32},
        "markers":{"pivot":{"part":"base"},"end":{"part":"arm","anchor":"end"}}
    }))
    .unwrap();
    let mut worlds = Worlds::default();
    let mut front = prepare(&group, &axes(), &doc, &product, &[0, 400], &mut worlds).unwrap();
    group.camera = None;
    group.canvas = None;
    group.action = "fold".into();
    let mut other = prepare(&group, &axes(), &doc, &product, &[0, 400], &mut worlds).unwrap();
    assert_eq!(front.used(), ["turn", "hinge"]);
    assert_eq!((front.dimension(), front.units()), (2, "screen_px"));
    assert_eq!((other.dimension(), other.units()), (3, "world"));
    let q = [1., 0., 0., 0.];
    let at = front.observe(0, Some(&q), &mut worlds).unwrap();
    let end = at.points["end"].unwrap();
    assert!((end[0] - 16.).abs() < 1e-4 && (end[1] - 24.).abs() < 1e-4 && end[2] == 0.);
    let hidden = other.observe(1, None, &mut worlds).unwrap();
    assert!(hidden.points["pivot"].is_some());
    assert_eq!(hidden.missing["end"], "hidden");
    assert_eq!(hidden.parameters["turn"].source, ParamValueSource::Default);
    assert!(front
        .observe(0, Some(&[0., 2., 0., 0.]), &mut worlds)
        .is_err());
    let fresh = front.observe(1, None, &mut worlds).unwrap();
    assert_eq!(fresh.points["end"], Some([24., 16., 0.]));
    let repeat = front.observe(0, Some(&q), &mut worlds).unwrap();
    assert_eq!(repeat.points, at.points);
    assert_eq!(repeat.branch, at.branch);
}

fn view_fixture() -> (Document, Group) {
    let mut doc = assembly();
    let driver = doc.drivers.get_mut("expand").unwrap();
    driver.scope = RigDriverScope::ViewRelative;
    driver.input = voxlet_compiler::entity::DriverInputSpec::ViewAzimuthDeg {
        reference_bone: "base".into(),
        front_axis: [0., -1., 0.],
        right_axis: [1., 0., 0.],
        zero_offset_deg: 0.,
        transition_deg: 0.,
    };
    let group: Group = serde_json::from_value(json!({
        "rep":"solid","action":"fold",
        "camera":{"size":[32,32],"yaw_deg":0,"pitch_deg":0,"target":[0,0,0],"ortho_height":32},
        "markers":{"p":{"part":"arm","particle":{"kind":"point","patch":"strip","point_id":"center"}}}
    })).unwrap();
    (doc, group)
}

#[test]
fn a_turn_can_leave_camera_coverage_without_losing_geometric_diagnostics() {
    let (doc, group) = view_fixture();
    let product = doc.compile("solid").unwrap();
    let mut worlds = Worlds::default();
    let mut p = prepare(&group, &axes(), &doc, &product, &[0], &mut worlds).unwrap();
    let front = p.observe(0, None, &mut worlds).unwrap();
    let turned = p.observe(0, Some(&[1., 0., 0., 0.]), &mut worlds).unwrap();
    assert!(!front.has_uncovered());
    assert!(turned.has_uncovered());
    assert_eq!(turned.view_uncovered["expand"], "outside_calibrated_range");
    assert_ne!(front.branch, turned.branch);
    assert!(turned.points["p"].is_some());
}

#[test]
fn a_parent_turn_crossing_the_back_seam_splits_two_covered_views() {
    let (mut doc, mut group) = view_fixture();
    let driver = doc.drivers.get_mut("expand").unwrap();
    driver.samples[0].input = -180.;
    driver.samples[1].input = 180.;
    group.camera.as_mut().unwrap().yaw_deg = -135.;
    let product = doc.compile("solid").unwrap();
    let mut worlds = Worlds::default();
    let mut p = prepare(&group, &axes(), &doc, &product, &[0], &mut worlds).unwrap();
    let a = p
        .observe(0, Some(&[0.4999, 0., 0., 0.]), &mut worlds)
        .unwrap();
    let b = p
        .observe(0, Some(&[0.5001, 0., 0., 0.]), &mut worlds)
        .unwrap();
    assert!(!a.has_uncovered() && !b.has_uncovered());
    assert_eq!(
        a.base_camera_yaw_rad,
        product.bundle.camera_presets[0].yaw_rad
    );
    assert_eq!(a.camera_yaw_rad, -135_f32.to_radians());
    assert!(a.view_azimuth_deg["expand"].unwrap() < -179.);
    assert!(b.view_azimuth_deg["expand"].unwrap() > 179.);
    assert!((a.points["p"].unwrap()[1] - b.points["p"].unwrap()[1]).abs() > 1.9);
    assert_ne!(a.branch, b.branch);
    let c = p
        .observe(0, Some(&[0.5002, 0., 0., 0.]), &mut worlds)
        .unwrap();
    assert_eq!(b.branch, c.branch);
}

#[test]
fn resolve_generated_addresses_once_and_reject_ambiguous_samples() {
    use voxlet_compiler::entity::Representation;
    let mut doc = assembly();
    let Representation::Surface(model) = doc.representations.get_mut("solid").unwrap() else {
        panic!("missing surface fixture")
    };
    let plane = serde_json::from_value(json!({
        "material":{"rgb":[80,90,100]},"shape":{"kind":"plane","size":[2,3]}
    }))
    .unwrap();
    model
        .nodes
        .get_mut("base")
        .unwrap()
        .patches
        .insert("plate".into(), plane);
    let mut product = doc.compile("solid").unwrap();
    let SourceMap::Surface { parts } = &product.locations else {
        panic!("missing map")
    };
    let address = parts["base"].points[0];
    let group: Group = serde_json::from_value(json!({
        "rep":"solid","action":"cycle",
        "markers":{"p":{"part":"base","particle":{
            "kind":"sample","patch":"plate","section":address.section,"uv":address.uv
        }}}
    }))
    .unwrap();
    let mut worlds = Worlds::default();
    let mut p = prepare(&group, &axes(), &doc, &product, &[0], &mut worlds).unwrap();
    let observed = p.observe(0, None, &mut worlds).unwrap();
    let mut replay = Replay::new(&product.bundle);
    replay.play(&product.bundle.actors[0].id, "cycle").unwrap();
    let frame = replay.sim.peek_world();
    let reference = locate(
        &product.bundle,
        &product.locations,
        &frame,
        &frame.actors[0],
        &group.markers["p"],
    )
    .unwrap();
    assert_eq!(
        observed.points["p"],
        Some(reference.position.map(f64::from))
    );
    let SourceMap::Surface { parts } = &mut product.locations else {
        panic!("missing map")
    };
    parts.get_mut("base").unwrap().points.push(address);
    let err = prepare(
        &group,
        &axes(),
        &doc,
        &product,
        &[0],
        &mut Worlds::default(),
    )
    .err()
    .unwrap();
    assert!(err.contains("ambiguous compiled particle"));
}

#[test]
fn activated_morph_only_splits_a_branch_with_a_measured_position_delta() {
    let product_doc = assembly();
    let product = product_doc.compile("solid").unwrap();
    let mut worlds = Worlds::default();
    let mut group: Group=serde_json::from_value(json!({"rep":"solid","action":"cycle",
        "markers":{"center":{"part":"arm","particle":{"kind":"point","patch":"strip","point_id":"center"}}}
    })).unwrap();
    for (id, should_change) in [("center", true), ("edge", false)] {
        group.markers.get_mut("center").unwrap().particle =
            Some(crate::playback::Particle::Point {
                patch: "strip".into(),
                point_id: id.into(),
            });
        let mut p = prepare(&group, &axes(), &product_doc, &product, &[0], &mut worlds).unwrap();
        let before = p.observe(0, Some(&[0., 0., 0., 0.]), &mut worlds).unwrap();
        let after = p.observe(0, Some(&[0., 0., 0.5, 0.]), &mut worlds).unwrap();
        assert_eq!(before.branch != after.branch, should_change);
    }
}

mod index;
mod joints;
mod knots;
mod layer;
mod pipeline;
mod progress;
