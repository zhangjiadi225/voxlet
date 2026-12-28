use glam::Vec3;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use voxlet_authoring::scene::{Cast, Scene, WorldRegion};
use voxlet_compiler::entity::{Document, REST};
use voxlet_format::{VoxletLimits, VoxletWorldBundle, CAP_INTERACTIONS};
use voxlet_sim::{
    packet::HostPacket, ActorQuery, NearbyActors, ParamValueSource, VoxletSimulation,
};

fn source(name: &str) -> Document {
    let movement =
        |ms, x| json!({"ms":ms,"translation":[x,0,0],"rotation_quat":[0,0,0,1],"scale":[1,1,1]});
    let mut doc = json!({
        "schema_version":5,"entity_id":name,
        "parts":{"arm":{"role":"holder"},"slider":{"role":"moving part","parent":"arm"}},
        "representations":{"solid":{"kind":"surface","spacing":0.4,"nodes":{
            "arm":{"anchors":{"socket":[0,0,0]}},
            "slider":{"offset":[1,0,0],"anchors":{"tip":[0.5,0,0],"pin":[0,1,0]},
                "patches":{"marker":{"material":{"rgb":[237,161,91]},"shape":{"kind":"box","size":[1,1,1]}}}}
        }}}
    });
    if name == "source" {
        doc["actions"]["travel"] = json!({"beats_ms":[0,1000],
            "representation_tracks":{"solid":{"arm":{"kind":"trs","keys":[movement(0,0),movement(1000,2)]}}}});
    } else if name == "door" {
        doc["params"]["pressure"] = json!({"kind":"scalar","min":0,"max":1,"default_value":0,"allow_action":true,"allow_host":false});
        doc["actions"]["open"] = json!({"beats_ms":[0,2000],
            "representation_tracks":{"solid":{"slider":{"kind":"trs","keys":[movement(0,0),movement(2000,4)]}}}});
    }
    serde_json::from_value(doc).unwrap()
}

fn cast() -> Value {
    // Reverse dependency order in the actor table on purpose.
    json!({"id":"test",
        "assets":{
            "tool":{"directory":"source","rep":"solid"},
            "door":{"directory":"door","rep":"solid"},
            "token":{"directory":"token","rep":"solid"}
        },
        "actors":{
            "a_door":{"asset":"door","position":[2,8,0]},
            "b_token":{"asset":"token","position":[20,-15,1]},
            "c_lamp":{"asset":"token","position":[20,15,1]},
            "other":{"asset":"token","position":[100,-100,0]},
            "z_tool":{"asset":"tool","action":"travel","yaw_deg":90,"scale":2,"position":[2,0,0]}
        },
        "environment":{"base_ground_z":0,
            "interactions":{
                "follows":[
                    {"source":{"actor":"a_door","part":"slider"},"target":{"actor":"c_lamp"}},
                    {"source":{"actor":"z_tool","part":"slider","anchor":"tip","offset":[0.5,0,0]},
                     "target":{"actor":"b_token","part":"slider","anchor":"pin"}}
                ],
                "contacts":[{
                    "source":{"actor":"b_token","part":"slider","anchor":"pin"},
                    "target":{"actor":"a_door","part":"arm","anchor":"socket"},
                    "radius":0.5,"falloff":3,
                    "response":{"actor":"a_door","action":"open","drive":"proximity","param":"pressure"}
                }]
            },
            "staging":{"surfaces":[{"actor":"a_door","part":"slider","param":"pressure"}]}
        }
    })
}

fn compile(value: Value) -> Result<Scene, String> {
    let scene: Cast = serde_json::from_value(value).unwrap();
    let library: BTreeMap<_, _> = ["source", "door", "token"]
        .map(|n| (n.to_owned(), source(n)))
        .into();
    scene.compile_sources(&library)
}

fn player(scene: Scene) -> VoxletSimulation {
    let bytes = scene.world.encode_vxc().unwrap();
    assert_ne!(bytes[6] & CAP_INTERACTIONS as u8, 0);
    let world = VoxletWorldBundle::decode_vxc(&bytes, &VoxletLimits::default()).unwrap();
    assert_eq!(
        world.environment.interactions,
        scene.world.environment.interactions
    );
    VoxletSimulation::new(world)
}

fn close(a: f32, b: f32) {
    assert!((a - b).abs() < 0.0001, "got {a}, expected {b}");
}

fn seek(sim: &mut VoxletSimulation, time_ms: u64) {
    sim.try_apply_packet(HostPacket::SeekTimeline {
        time_ms,
        group: Some("*".into()),
    })
    .unwrap();
}

fn check(sim: &VoxletSimulation, y: f32, value: f32) {
    let sample = sim.peek_world();
    let pos = |name| {
        sample
            .actor(name)
            .unwrap()
            .root
            .transform_point3(Vec3::ZERO)
    };
    let token = pos("b_token");
    close(token.x, 1.);
    close(token.y, y - 1.);
    let door = sample.actor("a_door").unwrap();
    let p = &door.resolved_params[0];
    assert_eq!(p.source, ParamValueSource::Interaction);
    close(p.value, value);
    close(sim.resolved_actor_params("a_door")[0].value, value);
    close(
        sample
            .frame
            .staging
            .as_ref()
            .unwrap()
            .surfaces
            .values()
            .next()
            .unwrap()
            .1
            .progress,
        value,
    );
    assert_eq!(door.requested, if value > 0. { "open" } else { REST });
    // An outgoing follow reads the *reacted* pose, with no frame of lag.
    close(pos("c_lamp").x, 3. + 4. * value);
    assert_eq!(sample.actors.len(), 5);
    assert_eq!(sample.frame.surfel_instances.len(), 5);
}

#[test]
fn solved_anchor_and_contact_tracks_round_trip_and_ignore_seek_history() {
    let scene = compile(cast()).unwrap();
    let point = &scene
        .stage
        .cast
        .environment
        .as_ref()
        .unwrap()
        .interactions
        .follows[1]
        .source;
    assert_eq!(point.anchor.as_deref(), Some("tip"));
    let bound = &scene.world.environment.interactions.follows[1].source;
    assert!(bound.anchor.is_none());
    assert_eq!(bound.offset, [1., 0., 0.]);
    let mut sim = player(scene);
    for (ms, y, value) in [
        (0, 4., 0.),
        (1000, 8., 1.),
        (500, 6., 0.5),
        (0, 4., 0.),
        (500, 6., 0.5),
    ] {
        seek(&mut sim, ms);
        check(&sim, y, value);
    }
    sim.try_apply_packet(HostPacket::SetPaused { paused: true })
        .unwrap();
    sim.step(65.);
    check(&sim, 6., 0.5);
    sim.try_apply_packet(HostPacket::SetPaused { paused: false })
        .unwrap();
    sim.try_apply_packet(HostPacket::SetTimeScale { scale: -1. })
        .unwrap();
    sim.step(75.);
    check(&sim, 5.7, 0.4);
    sim.try_apply_packet(HostPacket::SetTimeScale { scale: 1. })
        .unwrap();
    sim.reset_and_seek(500);
    check(&sim, 6., 0.5);
}

#[test]
fn contact_edges_match_the_radius_and_peeking_never_consumes_them() {
    use voxlet_sim::packet::EngineEvent;
    let mut sim = player(compile(cast()).unwrap());
    sim.drain_events();
    sim.try_apply_packet(HostPacket::SetPaused { paused: true })
        .unwrap();
    for (ms, expected) in [
        (500, None),
        (1000, Some(true)),
        (1000, None),
        (500, Some(false)),
        (0, None),
    ] {
        seek(&mut sim, ms);
        let _ = sim.peek_world();
        let _ = sim.peek_observed();
        assert!(sim.drain_events().is_empty());
        sim.step(0.);
        sim.step(16.);
        let edges: Vec<_> = sim
            .drain_events()
            .into_iter()
            .filter_map(|event| match event {
                EngineEvent::ContactChanged {
                    contact_index,
                    source_id,
                    target_id,
                    actor_id,
                    active,
                    at_ms,
                } => {
                    assert_eq!(contact_index, 0);
                    assert_eq!(source_id, "b_token");
                    assert_eq!(target_id, "a_door");
                    assert_eq!(actor_id, "a_door");
                    assert_eq!(at_ms, ms);
                    Some(active)
                }
                _ => None,
            })
            .collect();
        assert_eq!(edges, expected.into_iter().collect::<Vec<_>>());
    }
}

#[test]
fn moving_the_leader_without_advancing_the_clip_changes_the_response_immediately() {
    let mut sim = player(compile(cast()).unwrap());
    seek(&mut sim, 0);
    check(&sim, 4., 0.);
    sim.try_apply_packet(HostPacket::SetPaused { paused: true })
        .unwrap();
    sim.try_apply_packet(HostPacket::SetActorTransform {
        actor_id: "z_tool".into(),
        position: [2., 4., 0.],
        yaw: std::f32::consts::FRAC_PI_2,
        scale: Some(2.),
        duration_ms: 0,
    })
    .unwrap();
    check(&sim, 8., 1.);
    assert_eq!(sim.actor_playback("a_door").unwrap().clip_id, "open");
    sim.try_apply_packet(HostPacket::ResetActorTransform {
        actor_id: "z_tool".into(),
    })
    .unwrap();
    check(&sim, 4., 0.);
}

#[test]
fn clock_response_uses_the_recipient_clock_until_contact_ends() {
    let mut raw = cast();
    raw["environment"]["interactions"]["contacts"][0]["response"]["drive"] = json!("clock");
    let mut sim = player(compile(raw).unwrap());
    seek(&mut sim, 900);
    let frame = sim.peek_world();
    let door = frame.actor("a_door").unwrap();
    assert_eq!(door.requested, "open");
    close(door.progress, 0.45);
    seek(&mut sim, 500);
    let frame = sim.peek_world();
    assert_eq!(frame.actor("a_door").unwrap().requested, REST);
    close(frame.actor("a_door").unwrap().resolved_params[0].value, 0.5);
}

#[test]
fn actor_queries_and_reordered_live_rosters_share_rendered_roots() {
    let mut sim = player(compile(cast()).unwrap());
    seek(&mut sim, 1000);
    let mut specs = sim.bundle.actors.clone();
    specs.reverse();
    sim.reconcile_actor_specs(specs, &Default::default());
    check(&sim, 8., 1.);
    let near = sim
        .observe_actors(
            1,
            &ActorQuery {
                near: Some(NearbyActors {
                    actor_id: "a_door".into(),
                    radius: 1.5,
                    limit: None,
                }),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(near["actors"].as_array().unwrap().len(), 1);
    let nearest = &near["actors"][0];
    assert_eq!(nearest["id"], "b_token");
    close(nearest["distance"].as_f64().unwrap() as f32, 2f32.sqrt());
    close(nearest["position"][1].as_f64().unwrap() as f32, 7.);
    let gate = sim.control_actor("a_door", true).unwrap();
    assert_eq!(gate["requestedClip"], "open");
    let mut reduced = sim.bundle.clone();
    reduced
        .environment
        .interactions
        .retain(|id| id != "b_token");
    reduced.actors.retain(|a| a.id != "b_token");
    sim.reconcile_cast(reduced, &Default::default());
    let observed = sim.peek_world();
    assert_eq!(observed.actors.len(), 4);
    assert_eq!(observed.actor("a_door").unwrap().requested, REST);
    close(observed.actor("c_lamp").unwrap().root.w_axis.x, 3.);
}

#[test]
fn movement_tween_reaches_the_sensor_in_the_current_frame() {
    let mut sim = player(compile(cast()).unwrap());
    sim.try_apply_packet(HostPacket::SetActorTransform {
        actor_id: "z_tool".into(),
        position: [2., 4., 0.],
        yaw: std::f32::consts::FRAC_PI_2,
        scale: Some(2.),
        duration_ms: 400,
    })
    .unwrap();
    for _ in 0..4 {
        sim.step(50.);
    }
    check(&sim, 6.8, 1. - 0.7 / 3.);
    for _ in 0..4 {
        sim.step(50.);
    }
    check(&sim, 9.6, 1. - 1.1 / 3.);
}

#[test]
fn invalid_contacts_anchors_writers_and_dependency_cycles_fail_before_playback() {
    for (path, value, reason) in [
        ("/follows/1/source/anchor", json!("absent"), "anchor"),
        ("/follows/0/source/part", json!("absent"), "part"),
        ("/follows/0/source/actor", json!("absent"), "actor"),
        ("/contacts/0/radius", json!(0), "positive radius"),
        ("/contacts/0/falloff", json!(-1), "falloff"),
        ("/contacts/0/response/param", json!("missing"), "scalar"),
        ("/contacts/0/response/action", json!("missing"), "action"),
        ("/follows/0/target/actor", json!("z_tool"), "cycle"),
        (
            "/follows/0/target/actor",
            json!("b_token"),
            "multiple follow",
        ),
    ] {
        let mut raw = cast();
        *raw["environment"]["interactions"]
            .pointer_mut(path)
            .unwrap() = value;
        let error = compile(raw).err().expect("must reject");
        assert!(error.contains(reason), "{path} expected {reason}: {error}");
    }
    let mut raw = cast();
    let contacts = &mut raw["environment"]["interactions"]["contacts"];
    let duplicate = contacts[0].clone();
    contacts.as_array_mut().unwrap().push(duplicate);
    assert!(compile(raw).err().unwrap().contains("multiple action"));
}

#[test]
fn residency_keeps_dependencies_and_drops_all_links_to_removed_actors() {
    let region = |x: f32, y: f32| WorldRegion {
        min: [x - 1., y - 1., -1.],
        max: [x + 1., y + 1., 1.],
        always_loaded: Default::default(),
    };
    let (cast_view, world) = region(2., 8.).select(compile(cast()).unwrap()).unwrap();
    assert_eq!(world.actors.len(), 4);
    assert!(!cast_view.actors.contains_key("other"));
    world.encode_vxc().unwrap();
    let (outside, world) = region(100., -100.)
        .select(compile(cast()).unwrap())
        .unwrap();
    assert_eq!(world.actors.len(), 1);
    assert!(world.environment.interactions.is_empty());
    assert!(outside.environment.unwrap().interactions.is_empty());
    let mut world = compile(cast()).unwrap().world;
    world.actors.retain(|actor| actor.id != "b_token");
    assert!(world.encode_vxc().is_err());
    world.environment.interactions.retain(|id| id != "b_token");
    assert!(!world.environment.interactions.references("b_token"));
    assert_eq!(world.environment.interactions.follows.len(), 1);
    assert!(world.environment.interactions.contacts.is_empty());
    world.encode_vxc().unwrap();
}

#[test]
fn interaction_chunk_is_gated_and_limits_checked() {
    let world = compile(cast()).unwrap().world;
    let mut bytes = world.encode_vxc().unwrap();
    bytes[6] ^= CAP_INTERACTIONS as u8;
    assert!(VoxletWorldBundle::decode_vxc(&bytes, &VoxletLimits::default()).is_err());
    let limits = VoxletLimits {
        max_drivers_per_rig: 0,
        ..Default::default()
    };
    assert!(world
        .validate_limits(&limits)
        .unwrap_err()
        .to_string()
        .contains("too many contacts"));
    let mut raw = cast();
    raw["environment"]["interactions"] = json!({});
    let explicit = compile(raw.clone()).unwrap().world.encode_vxc().unwrap();
    raw["environment"]
        .as_object_mut()
        .unwrap()
        .remove("interactions");
    let implicit = compile(raw).unwrap().world.encode_vxc().unwrap();
    assert_eq!(explicit, implicit);
    assert_eq!(implicit[6] & CAP_INTERACTIONS as u8, 0);
}

#[test]
fn site_coordinates_follow_the_sampled_anchor_without_changing_the_player_bundle() {
    use voxlet_authoring::scene::SiteQuery;
    let mut recipe = cast();
    let original = compile(recipe.clone()).unwrap();
    assert!(serde_json::to_value(&original.stage.cast)
        .unwrap()
        .get("sites")
        .is_none());
    recipe["sites"] = json!({"grip":{"actor":"z_tool","uses":["hold"],
        "marker":{"part":"slider","anchor":"tip"}}});
    let scene = compile(recipe).unwrap();
    assert_eq!(
        scene.world.encode_vxc().unwrap(),
        original.world.encode_vxc().unwrap()
    );
    for (ms, y) in [(0, 3.), (500, 5.)] {
        let sites = scene.sites(&SiteQuery::default(), ms, None).unwrap();
        let p = &sites["sites"][0]["world"];
        close(p[0].as_f64().unwrap() as f32, 2.);
        close(p[1].as_f64().unwrap() as f32, y);
    }
}
