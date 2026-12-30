use glam::{Quat, Vec3};
use serde_json::json;
use std::collections::BTreeMap;
use voxlet_authoring::{
    playback::{locate, Marker, Replay},
    scene::{Cast, Scene},
};
use voxlet_compiler::entity::Document;
use voxlet_format::{VoxletLimits, VoxletWorldBundle};
use voxlet_sim::{
    observation::ObservedFrame,
    packet::{HostPacket, TimedActorPoseLayer},
    ParamValueSource,
};

// Opaque one-pixel tiles make the hand's drawing origin an independent nib probe.
fn dot() -> String {
    voxlet_compiler::pipelines::sprite::parts::PngTile::from_rgba(1, 1, &[30, 60, 90, 255], [0, 0])
        .expect("one-pixel drawing")
        .png
}

fn writer(scale: u16, nib_x: u16) -> Document {
    let px = |x: u16, y: u16| [x * scale, y * scale];
    let pose = |ms, x: u16, deg: f32| {
        json!({
            "ms":ms, "translation":[x * scale,0,0], "scale":[1,1,1],
            "rotation_quat":Quat::from_rotation_z(deg.to_radians()).to_array()
        })
    };
    serde_json::from_value(json!({
        "schema_version":5, "entity_id":"writer",
        "parts":{
            "torso":{"role":"body"}, "foot.l":{"role":"foot","parent":"torso"},
            "head":{"role":"head","parent":"torso"}, "arm.l":{"role":"arm","parent":"torso"},
            "hand.l":{"role":"hand","parent":"arm.l"}
        },
        "actions":{
            "write":{"beats_ms":[0,1000],"representation_tracks":{"front":{"hand.l":{
                "kind":"trs","keys":[pose(0,0,-75.),pose(1000,40,-105.)]
            }}}},
            "turn":{"beats_ms":[0,500,1000],"angles_deg":{"head":[0,45,0]}}
        },
        "representations":{"front":{"kind":"pixels","canvas":px(160,320),"world_height":160,
            "live":{"tiles":{"body":{"png":dot()},"pen":{"png":dot(),"origin":px(20,200)}},
                "layers":[
                {"part":"torso","pivot":px(80,200),"frames":["body"]},
                {"part":"foot.l","pivot":px(70,310),"frames":["body"],"anchors":{"sole":px(70,320)}},
                {"part":"head","pivot":px(80,120),"frames":["body"],"anchors":{"nose":px(80,100)}},
                {"part":"arm.l","pivot":px(60,180),"frames":["body"]},
                {"part":"hand.l","pivot":px(40,200),"frames":["pen"],"anchors":{"nib":px(nib_x,200)}}
            ]}
        }}
    })).unwrap()
}

fn writing_scene() -> (Cast, BTreeMap<String, Document>) {
    // Keep the page still. A reaction that rotates the paper would move the
    // observed mark *after* the contact sensor measures it.
    let desk = json!({
        "schema_version":5,"entity_id":"desk","parts":{"paper":{"role":"surface"}},
        "params":{"ink":{"kind":"scalar","min":0,"max":1,"default_value":0,"allow_action":true,"allow_host":false}},
        "representations":{"front":{"kind":"pixels","canvas":[40,80],"world_height":40,
            "live":{"tiles":{"dot":{"png":dot()}},"layers":[
                {"part":"paper","pivot":[20,40],"frames":["dot"],"anchors":{"mark":[25,30]}}
            ]}
        }}
    });
    // A rigid 3D follower exercises mixed live/surface links.
    let token = json!({
        "schema_version":5,"entity_id":"token","parts":{"body":{"role":"marker"}},
        "representations":{"solid":{"kind":"surface","spacing":0.4,"nodes":{
            "body":{"anchors":{"pin":[0,1,0]},"patches":{"dot":{
                "material":{"rgb":[90,160,220]},"shape":{"kind":"box","size":[1,1,1]}
            }}}
        }}}
    });
    let cast = json!({
        "id":"writing",
        "assets":{
            "writer":{"directory":"writer","rep":"front"},
            "desk":{"directory":"desk","rep":"front"},
            "token":{"directory":"token","rep":"solid"}
        },
        "actors":{
            "writer":{"asset":"writer","action":"write"},
            "desk":{"asset":"desk","position":[-15,0,0],"scale":2},
            "token":{"asset":"token","position":[40,0,0]}
        },
        "environment":{"base_ground_z":0,"interactions":{
            "follows":[{
                "source":{"actor":"writer","part":"hand.l","anchor":"nib","offset":[2,0,0]},
                "target":{"actor":"token","part":"body","anchor":"pin"}
            }],
            "contacts":[{
                "source":{"actor":"writer","part":"hand.l","anchor":"nib"},
                "target":{"actor":"desk","part":"paper","anchor":"mark"},
                "radius":1,"falloff":4,"response":{"actor":"desk","param":"ink"}
            }]
        }}
    });
    (
        serde_json::from_value(cast).unwrap(),
        [
            ("writer".into(), writer(1, 20)),
            ("desk".into(), serde_json::from_value(desk).unwrap()),
            ("token".into(), serde_json::from_value(token).unwrap()),
        ]
        .into(),
    )
}

fn point(scene: &Scene, frame: &ObservedFrame, actor: &str, part: &str, anchor: &str) -> Vec3 {
    let marker = Marker {
        part: part.into(),
        anchor: Some(anchor.into()),
        particle: None,
    };
    let loc = locate(
        &scene.world,
        scene.source_map(actor).unwrap(),
        frame,
        frame.actor(actor).unwrap(),
        &marker,
    )
    .unwrap();
    loc.position.into()
}

#[test]
fn live_2d_160_height_left_hand_writes_across_a_level_page_during_a_head_turn() {
    let (cast, sources) = writing_scene();
    let scene = cast.compile_sources(&sources).unwrap();
    let links = &scene.world.environment.interactions;
    assert_eq!(links.follows[0].source.offset, [-18., 0., 0.]);
    assert_eq!(links.follows[0].target.offset, [0., 1., 0.]);
    assert_eq!(links.contacts[0].source.offset, [-20., 0., 0.]);
    assert_eq!(links.contacts[0].target.offset, [5., -10., 0.]);
    let bytes = scene.world.encode_vxc().unwrap();
    let decoded = VoxletWorldBundle::decode_vxc(&bytes, &VoxletLimits::default()).unwrap();
    assert_eq!(&decoded.environment.interactions, links);
    let mut writing = Replay::new(&decoded);
    let mut turning = Replay::new(&decoded);
    turning
        .sim
        .try_apply_packet(HostPacket::SetActorPoseLayers {
            actor_id: "writer".into(),
            layers: vec![TimedActorPoseLayer {
                root_bone_id: "head".into(),
                clip_id: "turn".into(),
                weight: 1.,
                start_ms: Some(0),
            }],
        })
        .unwrap();

    // At 160 logical pixels high one world unit is one logical pixel. The
    // wrist translates 20 units while the 10-unit nib sweeps +/-15 degrees.
    let half_stroke = 10. + 10. * 15f32.to_radians().sin();
    let (mut nib_error, mut slip, mut head_turn) = (0f32, 0f32, 0f32);
    for ms in (0..=1000).step_by(10) {
        let a = writing.at(ms).unwrap();
        let b = turning.at(ms).unwrap();
        let marker = |frame, part, anchor| point(&scene, frame, "writer", part, anchor);
        let nib = marker(&b, "hand.l", "nib");
        let foot = marker(&b, "foot.l", "sole");
        let paper = point(&scene, &b, "desk", "paper", "mark");
        let expected = paper + Vec3::X * half_stroke * (ms as f32 / 500. - 1.);
        nib_error = nib_error.max(nib.distance(expected));
        slip = slip.max(foot.distance(Vec3::new(-5., 0., 0.)));
        head_turn = head_turn.max(marker(&a, "head", "nose").distance(marker(&b, "head", "nose")));
        assert_eq!(nib, marker(&a, "hand.l", "nib"));
        assert_eq!(foot, marker(&a, "foot.l", "sole"));
        let pose = b.actor("writer").unwrap();
        let pen = b.frame.layer_instances[pose.layers.clone()].last().unwrap();
        assert!(nib.distance(pen.tile_to_world.w_axis.truncate()) < 0.001);
        let pin = point(&scene, &b, "token", "body", "pin");
        assert!(pin.distance(pen.tile_to_world.transform_point3(Vec3::X * 2.)) < 0.001);
        let ink = &b.actor("desk").unwrap().resolved_params[0];
        assert_eq!(ink.source, ParamValueSource::Interaction);
        assert_eq!(ink.value, a.actor("desk").unwrap().resolved_params[0].value);
        let pressure = (1. - (nib.distance(paper) - 1.) / 4.).clamp(0., 1.);
        assert!((ink.value - pressure).abs() < 0.001, "ink at {ms}ms");
        if ms == 500 {
            assert_eq!(ink.value, 1.);
        }
    }
    eprintln!("101 frames at 160 px: max stroke error {nib_error}, foot drift {slip}, head displacement {head_turn}");
    assert!(nib_error <= 1. && slip <= 2. && head_turn > 5.);
}

#[test]
fn changing_the_source_revision_rebinds_the_named_anchor_in_source_pixels() {
    let (cast, mut sources) = writing_scene();
    let mut editable = cast.compile_sources(&sources).unwrap().stage.cast;
    let follow = &editable.environment.as_ref().unwrap().interactions.follows[0].source;
    assert_eq!(follow.anchor.as_deref(), Some("nib"));
    assert_eq!(follow.offset, [2., 0., 0.]);
    editable.assets.get_mut("writer").unwrap().revision = None;
    // Moving the nib breaks contact. Doubling source density at the
    // original nib location restores it without moving the world mark.
    for (scale, x, local, z, ink) in [(1, 10, -30., 45., 0.), (2, 20, -40., 50., 1.)] {
        sources.insert("writer".into(), writer(scale, x));
        let scene = editable.clone().compile_sources(&sources).unwrap();
        let source = &scene.world.environment.interactions.contacts[0].source;
        assert_eq!(source.offset, [local, 0., 0.]);
        assert!(source.anchor.is_none());
        let frame = Replay::new(&scene.world).at(500).unwrap();
        let nib = point(&scene, &frame, "writer", "hand.l", "nib");
        assert!(nib.distance(Vec3::new(-10., 0., z)) < 0.01);
        assert!((frame.actor("desk").unwrap().resolved_params[0].value - ink).abs() < 0.01);
    }
}

fn equipped_scene() -> (Cast, BTreeMap<String, Document>) {
    let (mut cast, mut sources) = writing_scene();
    let mut doc = serde_json::to_value(&sources["writer"]).unwrap();
    doc["parts"]["glove"] = json!({"role":"glove","parent":"arm.l"});
    doc["sockets"] = json!({
        "arm":{"parent":"torso","options":{"left":"arm.l"},"default":"left"},
        "tool":{"parent":"arm.l","options":{"glove":"glove","pen":"hand.l"},"default":"glove"}
    });
    doc["representations"]["front"]["live"]["layers"]
        .as_array_mut()
        .unwrap()
        .push(json!({"part":"glove","pivot":[40,200],"frames":["body"]}));
    sources.insert("writer".into(), serde_json::from_value(doc).unwrap());
    cast.actors.insert(
        "other".into(),
        serde_json::from_value(json!({"asset":"writer"})).unwrap(),
    );
    cast.actors
        .get_mut("writer")
        .unwrap()
        .equipment
        .insert("tool".into(), Some("pen".into()));
    (cast, sources)
}

#[test]
fn live_bindings_use_the_equipped_actors_own_rig() {
    let (cast, sources) = equipped_scene();
    let scene = cast.compile_sources(&sources).unwrap();
    let frame = Replay::new(&scene.world).at(500).unwrap();
    let rig = &frame.actor("writer").unwrap().rig_id;
    assert_ne!(rig, &frame.actor("other").unwrap().rig_id);
    assert_eq!(rig, &scene.stage.fittings["writer"].rig);
    assert_eq!(frame.actor("desk").unwrap().resolved_params[0].value, 1.);
}

#[test]
fn detached_live_parts_cannot_drive_contacts_or_follows_even_by_pivot() {
    let (cast, sources) = equipped_scene();
    // Both ends of the follow and the contact share this validation.
    for end in 0..4 {
        for anchor in [Some("nib"), None] {
            let mut bad = cast.clone();
            let links = &mut bad.environment.as_mut().unwrap().interactions;
            let point = links.points_mut().nth(end).unwrap();
            point.actor = "other".into();
            point.part = Some("hand.l".into());
            point.anchor = anchor.map(str::to_owned);
            let error = bad
                .compile_sources(&sources)
                .err()
                .expect("detached pen accepted");
            assert!(
                error.contains("other/hand.l: detached equipment"),
                "{error}"
            );
        }
    }
}

#[test]
fn a_selected_live_child_requires_its_parent_to_be_equipped() {
    let (mut cast, sources) = equipped_scene();
    cast.actors
        .get_mut("writer")
        .unwrap()
        .equipment
        .insert("arm".into(), None);
    let error = cast
        .compile_sources(&sources)
        .err()
        .expect("detached arm accepted");
    assert!(
        error.contains("writer/hand.l: detached equipment"),
        "{error}"
    );
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn a_world_trial_must_update_bindings_when_replacing_live_equipment() {
    use voxlet_authoring::repository::{Index, WorldEdit};
    use voxlet_compiler::media::storage::ScratchDir;

    let (cast, sources) = equipped_scene();
    let temp = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let library = temp.path();
    for (id, source) in sources {
        Index::create(&library.join(id), &source, Default::default()).unwrap();
    }
    let root = library.join("writing");
    cast.resolve(library).unwrap().save(&root).unwrap();
    let history = Scene::world_history(&root).unwrap();
    let mut request = json!({
        "mode":"world_trial","scene":"writing","base_revision":history["base_revision"],
        "actors":{"writer":{"asset":"writer","action":"write","equipment":{"tool":"glove"}}}
    });
    let trial = |v| {
        serde_json::from_value::<WorldEdit>(v)
            .unwrap()
            .apply(library)
    };
    let error = trial(request.clone()).unwrap_err();
    assert!(
        error.contains("writer/hand.l: detached equipment"),
        "{error}"
    );
    assert_eq!(Scene::world_history(&root).unwrap(), history);
    request["interactions"] = json!({"follows":[{
        "source":{"actor":"writer","part":"glove"},
        "target":{"actor":"token","part":"body","anchor":"pin"}
    }]});
    assert!(trial(request).unwrap()["candidate_revision"].is_string());
}

#[test]
fn unknown_or_invalid_live_anchors_report_the_writer_and_part() {
    let (cast, sources) = writing_scene();
    for (part, anchor, offset, expected) in [
        (Some("missing"), "nib", 0., "writer.missing.nib"),
        (Some("hand.l"), "lost", 0., "writer.hand.l.lost"),
        (
            None,
            "nib",
            0.,
            "writer: interaction anchor 'nib' requires a part",
        ),
        (Some("hand.l"), "nib", f32::NAN, "writer.hand.l.nib"),
    ] {
        let mut bad = cast.clone();
        let source = &mut bad.environment.as_mut().unwrap().interactions.contacts[0].source;
        source.part = part.map(String::from);
        source.anchor = Some(anchor.into());
        source.offset[0] = offset;
        let error = bad.compile_sources(&sources).err().unwrap();
        assert!(error.contains(expected), "{error}");
    }
}

#[test]
fn incompatible_source_maps_or_rigs_are_not_silently_treated_as_pivots() {
    use voxlet_compiler::entity::SourceMap;
    let (cast, sources) = writing_scene();
    let stage = cast.clone().compile_sources(&sources).unwrap().stage;
    for defect in ["baked", "canvas", "drawing", "anchor"] {
        let result = cast.clone().compile(|reference| {
            let id = &reference.directory;
            let mut item = sources[id].compile(&reference.rep)?;
            if id == "writer" {
                let ext = item.bundle.rigs[0].extensions.as_mut().unwrap();
                match defect {
                    "baked" => item.locations = SourceMap::Pixels { frames: vec![] },
                    "canvas" => {
                        let SourceMap::LiveLayers { canvas, .. } = &mut item.locations else {
                            unreachable!()
                        };
                        *canvas = [2, 2];
                    }
                    "drawing" => ext.live_layers = None,
                    _ => {
                        for layer in &mut ext.live_layers.as_mut().unwrap().layers {
                            layer.anchors.remove("nib");
                        }
                    }
                }
            }
            Ok((stage.sources[id].clone(), item))
        });
        let error = result.err().expect("invalid source accepted");
        assert!(error.contains("writer.hand.l.nib"), "{defect}: {error}");
    }
}
