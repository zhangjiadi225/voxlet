use voxlet_authoring::playback::{locate, Marker, MotionGoal, Replay};
use voxlet_compiler::entity::{Document, REST};

fn robot() -> Document {
    serde_json::from_str(include_str!(
        "../../../examples/authoring/inspector/entity.json"
    ))
    .unwrap()
}

fn directional_robot() -> Document {
    use voxlet_compiler::entity::{Action, DirectionVariantMap};

    let mut doc = robot();
    doc.schema_version = 5;
    doc.actions.insert(
        "side".into(),
        Action {
            beats_ms: vec![0, 50, 200],
            ..Default::default()
        },
    );
    doc.direction_variants.insert(
        "wave.r".into(),
        DirectionVariantMap {
            sectors: 4,
            variants: [(0, "side".into())].into(),
        },
    );
    doc
}

#[test]
fn transition_starts_on_the_displayed_directional_drawing() {
    use voxlet_sim::packet::HostPacket;

    let product = directional_robot()
        .encode("front")
        .unwrap()
        .decode()
        .unwrap();
    let actor = &product.bundle.actors[0].id;
    let mut playback = Replay::new(&product.bundle);
    playback.play(actor, "wave.r").unwrap();
    // At the exact interior key the new drawing already owns the tick.
    let before = playback.at(300).unwrap();
    let source = before.frame.card_instances[before.actor(actor).unwrap().cards.start].frame_index;
    playback.sim.apply_packet(HostPacket::PlayActorClip {
        actor_id: actor.clone(),
        clip_id: REST.into(),
    });
    let during = playback.sim.step_observed(16.);
    let pose = during.actor(actor).unwrap();
    assert_eq!(pose.transition.as_ref().unwrap().from_clip_id, "side");
    let draw = &during.frame.card_instances[pose.cards.start];
    assert!(draw.is_cross_clip_morph);
    assert_eq!(draw.prev_frame_index, source);
    assert_eq!(draw.frame_index, 0);
    let status = playback
        .sim
        .actor_playback_at(actor, Some(&during))
        .unwrap();
    assert_eq!(status.prev_frame_idx, source);

    // The displayed keys at 0, 50 and 200 ms run on the 1200 ms logical clock.
    for (index, expected_ms) in [(0, 0.), (1, 300.), (2, 1200.)] {
        playback.sim.apply_packet(HostPacket::SeekActorClip {
            actor_id: actor.clone(),
            clip_id: "wave.r".into(),
            progress: 0.5,
            frame_index: Some(index),
        });
        let sought = playback.sim.step_observed(0.);
        let status = playback
            .sim
            .actor_playback_at(actor, Some(&sought))
            .unwrap();
        assert_eq!(status.clock_clip_id.as_deref(), Some("wave.r"));
        assert_eq!(status.resolved_clip_id.as_deref(), Some("side"));
        assert_eq!(status.duration_ms, 1200);
        assert_eq!(status.local_frame_idx, index);
        assert_eq!(status.sample.sampled_ms, expected_ms);
        if index == 1 {
            assert_eq!(status.global_frame_idx, source);
        }
    }
}

#[test]
fn declared_direction_survives_encoding_and_uses_the_logical_phase() {
    use voxlet_authoring::{guard::Policy, query::Query};
    use voxlet_compiler::entity::DirectionVariantMap;

    let mut doc = directional_robot();
    for key in ["front", "solid"] {
        let product = doc.encode(key).unwrap().decode().unwrap();
        let actor = &product.bundle.actors[0].id;
        let mut playback = Replay::new(&product.bundle);
        playback.sim.camera.yaw_rad = 0.;
        playback.play(actor, "wave.r").unwrap();
        let frame = playback.at_view(300).unwrap();
        let pose = frame.actor(actor).unwrap();
        assert_eq!(pose.resolved.as_deref(), Some("side"));
        assert_eq!(
            pose.variant_basis.as_deref(),
            Some("direction_variant:wave.r:sector_0")
        );
        assert_eq!(pose.progress, 0.25);
        let status = playback.sim.actor_playback_at(actor, Some(&frame)).unwrap();
        assert_eq!(status.duration_ms, 1200);
        assert_eq!(status.resolved_clip_id.as_deref(), Some("side"));
        let mut take = playback.sim.capture_take(&frame, actor).unwrap();
        let replay = playback
            .sim
            .replay_take(actor, &take, |_, _| Ok(()))
            .unwrap();
        assert_eq!(
            replay.actor(actor).unwrap().variant_basis,
            pose.variant_basis
        );
        take.camera.yaw_rad = std::f32::consts::PI;
        assert_eq!(
            playback
                .sim
                .replay_take(actor, &take, |_, _| Ok(()))
                .err()
                .as_deref(),
            Some("variantMismatch")
        );
    }
    let trace = Query::Trace {
        rep: "front".into(),
        action: "wave.r".into(),
        marker: wave("front").moving,
        times_ms: vec![299, 300, 1200],
    }
    .run(&doc, &Policy::default())
    .unwrap();
    let samples = &trace["evidence"]["samples"];
    assert_eq!(samples[0]["sampled_beat"], 0);
    assert_eq!(samples[1]["sampled_beat"], 1);
    assert_eq!(samples[1]["beat"], 3);
    assert_eq!(samples[1]["clip"], "side");
    assert_eq!(samples[2]["sampled_beat"], 2);

    let goal = wave("front");
    let policy: Policy = serde_json::from_value(serde_json::json!({
        "rules":{"joint":{"kind":"join","rep":"front","action":"wave.r","beat":3,
            "moving":goal.moving,"reference":goal.reference,"tolerance":0}}
    }))
    .unwrap();
    let report = policy.inspect(&doc).unwrap();
    let joint = &report.checks["joint"];
    assert_eq!(joint.evidence["clip"], "side");
    assert_eq!(joint.evidence["beat"], 3);
    assert_eq!(joint.evidence["sampled_beat"], 1);
    assert!(joint.allowed_edits.is_empty());

    let cast: voxlet_authoring::scene::Cast = serde_json::from_value(serde_json::json!({
        "id":"turn","assets":{"body":{"directory":"robot","rep":"front"}},
        "actors":{"hero":{"asset":"body","action":"wave.r"}}
    }))
    .unwrap();
    let mut scene = cast
        .compile_sources(&[("robot".into(), doc.clone())].into())
        .unwrap();
    let check = serde_json::from_value(serde_json::json!({
        "expect":{"clip":{"kind":"clip","actor":"hero","action":"wave.r"}}
    }))
    .unwrap();
    let observed = scene.inspect(&check).unwrap();
    assert_eq!(observed["acceptance"]["passed"], true);
    assert_eq!(observed["samples"][0]["actors"][0]["clip"], "side");
    let ext = scene.world.rigs[0].extensions.as_mut().unwrap();
    ext.direction_variants[0]
        .variants
        .push((0, "wave.r".into()));
    assert!(scene.world.encode_vxc().is_err());

    for (id, sector, target) in [
        ("bad", 0, "side"),
        ("wave.r", 4, "side"),
        ("wave.r", 0, "bad"),
    ] {
        doc.direction_variants = [(
            id.into(),
            DirectionVariantMap {
                sectors: 4,
                variants: [(sector, target.into())].into(),
            },
        )]
        .into();
        assert!(doc.validate().unwrap_err().contains("direction"));
    }
}

#[test]
fn implicit_directions_remain_playable_but_cannot_certify_a_recording() {
    let mut doc = robot();
    for direction in ["front", "right", "back", "left"] {
        doc.actions
            .insert(format!("wave.r_{direction}"), doc.actions["wave.r"].clone());
    }
    let product = doc.encode("front").unwrap().decode().unwrap();
    let actor = &product.bundle.actors[0].id;
    let mut playback = Replay::new(&product.bundle);
    playback.play(actor, "wave.r").unwrap();
    let mut frame = playback.sim.step_observed(0.);
    assert_eq!(
        frame.actor(actor).unwrap().resolved.as_deref(),
        Some("wave.r_front")
    );
    assert_eq!(
        playback.sim.capture_take(&frame, actor).unwrap_err(),
        "undeclaredVariant"
    );
    let pose = &mut frame.actors[0];
    pose.variant_clip = pose.resolved.clone();
    pose.variant_basis = Some("direction_variant:wave.r:sector_0".into());
    assert_eq!(
        playback.sim.capture_take(&frame, actor).unwrap_err(),
        "undeclaredVariant"
    );
    assert!(playback.at(0).is_err());
}

fn wave(key: &str) -> MotionGoal {
    MotionGoal {
        action: "wave.r".into(),
        moving: Marker {
            part: "hand.r".into(),
            particle: None,
            anchor: Some("tip".into()),
        },
        reference: Marker {
            part: "upper.r".into(),
            particle: None,
            anchor: Some("elbow".into()),
        },
        axis: [-1., 0., 0.],
        window_ms: [200, 1000],
        cycles: 2,
        min_excursion: if key == "front" { 4. } else { 12. },
        return_tolerance: 0.5,
    }
}

#[test]
fn hiding_a_surface_part_in_one_action_keeps_it_in_the_next_action() {
    let mut doc = robot();
    doc.actions
        .insert("second".into(), doc.actions["wave.r"].clone());
    let edit = serde_json::from_value(serde_json::json!({
        "op":"set_appearance_track","part":"hand.r","action":"wave.r",
        "track":{"visibility":[{"ms":0,"visible":false}]}
    }))
    .unwrap();
    let candidate = doc.edited("solid", &[edit]).unwrap();
    let product = candidate.encode("solid").unwrap().decode().unwrap();
    let actor = &product.bundle.actors[0].id;
    let hand = product.bundle.rigs[0]
        .bones
        .iter()
        .position(|b| b.id == "hand.r")
        .unwrap();
    let mut replay = Replay::new(&product.bundle);
    for (start, action, hidden) in [
        (0, "wave.r", true),
        (300, "second", false),
        (600, "wave.r", true),
    ] {
        replay.play(actor, action).unwrap();
        for time in [start, start + 300] {
            let frame = replay.at(time).unwrap();
            let pose = frame.actor(actor).unwrap();
            assert_eq!(
                pose.hidden_bones.contains(&hand),
                hidden,
                "{action} at {time} ms"
            );
        }
    }
}

#[test]
fn one_way_travel_and_invalid_cycle_thresholds_explain_the_recovery() {
    let doc = robot();
    let product = doc.encode("solid").unwrap().decode().unwrap();
    let times = &doc.actions["wave.r"].beats_ms;
    let actor = &product.bundle.actors[0].id;
    let mut goal = wave("solid");
    goal.cycles = 0;
    let message = goal.measure(&product, actor, times).unwrap_err();
    assert!(message.contains("cycles") && message.contains("trace"));
    goal.cycles = 2;
    goal.return_tolerance = goal.min_excursion;
    let message = goal.measure(&product, actor, times).unwrap_err();
    assert!(message.contains("return_tolerance < min_excursion"));
}

#[test]
fn two_cycles_in_local_coordinates_on_decoded_frames_and_bones() {
    let doc = robot();
    for key in ["front", "solid"] {
        let product = doc.encode(key).unwrap().decode().unwrap();
        let times = &doc.actions["wave.r"].beats_ms;
        let actor = &product.bundle.actors[0].id;
        let mut goal = wave(key);
        let report = goal.measure(&product, actor, times).unwrap();
        let trace: Vec<_> = report
            .samples
            .iter()
            .map(|s| (s.time_ms, s.relative[0], s.moving.frame))
            .collect();
        assert!(report.passed, "{key} {:?} {trace:?}", report.failures);
        assert_eq!(report.cycles, 2);
        for (beat, s) in report.samples.iter().enumerate() {
            assert_eq!(s.clip, "wave.r");
            if key == "front" {
                assert_eq!(s.moving.frame, Some(1 + beat));
            } else {
                assert!(s.moving.bound_particles.unwrap() > 0);
            }
        }
        goal.axis = [1., 0., 0.];
        assert!(!goal.measure(&product, actor, times).unwrap().passed);
        goal.moving.part = "hand.l".into();
        goal.reference.part = "upper.l".into();
        assert!(!goal.measure(&product, actor, times).unwrap().passed);
        goal.action = "unknown".into();
        assert!(goal.measure(&product, actor, times).is_err());
    }
}

#[test]
fn only_target_moves_and_the_clock_belongs_to_the_replay() {
    let doc = robot();
    for key in ["front", "solid"] {
        let mut product = doc.encode(key).unwrap().decode().unwrap();
        let mut second = product.bundle.actors[0].clone();
        second.id = "other".into();
        second.initial_position = [130., 0., 0.];
        product.bundle.actors.push(second);
        let actor = &product.bundle.actors[0].id;
        let mut working = Replay::new(&product.bundle);
        working.at(71).unwrap();
        let mut replay = Replay::new(&working.sim.bundle);
        replay.play(actor, "wave.r").unwrap();
        let frame = replay.at(300).unwrap();
        let goal = wave(key);
        let distance = |id: &str| {
            let pose = frame.actor(id).unwrap();
            let at = |m| locate(&product.bundle, &product.locations, &frame, pose, m).unwrap();
            at(&goal.moving).relative_to(&at(&goal.reference)).x
        };
        assert!(distance(actor) < -goal.min_excursion);
        assert!(distance("other").abs() < 0.01);
        assert_eq!(frame.actor("other").unwrap().requested, REST);
        assert_eq!(working.sim.time_ms, 71);
        assert_eq!(replay.sim.time_ms, 300);
    }
}

#[test]
fn hold_boundaries_survive_disabled_interpolation_and_swinging_a_parent_is_insufficient() {
    let mut doc = robot();
    let key = "front";
    let product = doc.encode(key).unwrap().decode().unwrap();
    let actor = &product.bundle.actors[0].id;
    let mut replay = Replay::new(&product.bundle);
    replay.sim.subframe_smooth = false;
    replay.play(actor, "wave.r").unwrap();
    for (index, &time) in doc.actions["wave.r"].beats_ms.iter().enumerate() {
        let frame = replay.at(time).unwrap();
        let pose = frame.actor(actor).unwrap();
        assert_eq!(
            frame.frame.card_instances[pose.cards.start].frame_index,
            index as u32 + 1
        );
    }
    let action = doc.actions.get_mut("wave.r").unwrap();
    let motion = action.angles_deg.remove("forearm.r").unwrap();
    action.angles_deg.insert("upper.r".into(), motion);
    let report = wave(key)
        .measure(
            &doc.encode(key).unwrap().decode().unwrap(),
            actor,
            &doc.actions["wave.r"].beats_ms,
        )
        .unwrap();
    assert!(!report.passed);
    assert_eq!(report.cycles, 0);
}

#[test]
fn sampling_outside_the_declared_motion_window_is_not_evidence_of_a_goal() {
    use serde_json::json;
    use voxlet_authoring::guard::Policy;
    let policy: Policy = serde_json::from_value(json!({"rules":{"wave":{
        "rep":"solid","kind":"motion","goal":wave("solid")
    }}}))
    .unwrap();
    let outside = serde_json::from_value(json!({"rep":"solid","ops":[{
        "op":"insert_key","action":"wave.r","part":"forearm.r","local":true,
        "key":{"ms":50,"deg":1}
    }]}))
    .unwrap();
    let trial = policy.trial(&robot(), &[outside]).unwrap();
    assert!(trial.after.passed());
    assert_eq!(trial.stop, "missing_action_goals");
    assert!(trial.tracks[0].uncovered.contains("forearm.r"));
}

#[test]
fn local_trs_follows_the_decoded_pose_through_blending_preview_and_ik() {
    use glam::Vec3;
    use serde_json::json;
    use voxlet_authoring::guard::Policy;
    use voxlet_format::{BoneVisual, TwoBoneIkSpec};
    use voxlet_sim::packet::HostPacket;

    let source = robot();
    let motion = json!({"rep":"solid","ops":[{
        "op":"insert_key","action":"wave.r","part":"hand.r","local":true,
        "key":{"ms":250,"translation":[1,2,3],"rotation_quat":[0,0,0,1],"scale":[1,1,2]}
    }]});
    let mut clearance = json!({"rep":"solid","kind":"separation","action":"wave.r",
        "a":{"part":"hand.r","anchor":"tip"},"b":{"part":"forearm.r","anchor":"wrist"},
        "minimum":1});
    let policy: Policy = serde_json::from_value(json!({"rules":{"gap":clearance}})).unwrap();
    let trial = policy
        .trial(&source, &[serde_json::from_value(motion).unwrap()])
        .unwrap();
    assert!(trial.eligible);
    assert_eq!(trial.tracks.len(), 1);
    assert_eq!(trial.tracks[0].rep, "solid");
    assert_eq!(
        trial.before.artifacts["front"],
        trial.after.artifacts["front"]
    );
    clearance["minimum"] = json!(50);
    clearance["search"] = json!([{"part":"hand.r","deltas_deg":[-10]}]);
    let policy: Policy = serde_json::from_value(json!({"rules":{"gap":clearance}})).unwrap();
    let finding = &policy.inspect(&trial.candidate).unwrap().checks["gap"];
    assert_eq!(finding.status, voxlet_authoring::guard::Status::Fail);
    assert!(finding.allowed_edits.is_empty());
    let mut product = trial.candidate.encode("solid").unwrap().decode().unwrap();
    let rig = &mut product.bundle.rigs[0];
    let hand = rig.bones.iter().position(|b| b.id == "hand.r").unwrap();
    let parent = rig.bones[hand].parent_index.unwrap() as usize;
    // Attach two observation probes to the decoded joint. The authored
    // surface and its binding still supply the actual marker measurement.
    rig.bones[hand].visual = BoneVisual::IkLimb(TwoBoneIkSpec {
        upper_len: 2.,
        lower_len: 2.,
        rest_target: [0., 0., -2.],
        pole_hint: [0., 1., 0.],
        upper_brick_id: "upper".into(),
        lower_brick_id: "lower".into(),
    });
    rig.sockets.push(
        serde_json::from_value(json!({
            "id":"grip","label":"Grip","bone_id":"hand.r","local_offset":[0,0,-12]
        }))
        .unwrap(),
    );
    let actor = &product.bundle.actors[0].id;
    let mut replay = Replay::new(&product.bundle);
    let marker = wave("solid").moving;
    let observe = |frame: &voxlet_sim::observation::ObservedFrame| {
        let pose = frame.actor(actor).unwrap();
        let tip = locate(&product.bundle, &product.locations, frame, pose, &marker).unwrap();
        let tip = Vec3::from(tip.position);
        assert!(tip.distance(pose.sockets[0].1) < 0.001);
        let (joint, solution) = &pose.ik[0];
        assert_eq!(*joint, hand);
        assert!(
            solution
                .root_pos
                .distance(pose.bones[hand].transform_point3(Vec3::ZERO))
                < 0.001
        );
        let expected = solution.root_pos + (tip - solution.root_pos).normalize() * 2.;
        assert!(solution.end_pos.distance(expected) < 0.001);
        pose.bones[parent].inverse().transform_point3(tip)
    };
    replay.play(actor, REST).unwrap();
    replay.sim.apply_packet(HostPacket::PlayActorClip {
        actor_id: actor.clone(),
        clip_id: "wave.r".into(),
    });
    for _ in 0..4 {
        replay.sim.step(50.);
    }
    let blended = replay.sim.step_observed(50.);
    let pose = blended.actor(actor).unwrap();
    let w = pose.transition.as_ref().unwrap().weight;
    assert!(w > 0. && w < 1.);
    let offset = Vec3::new(w, 2. * w, -18. + 3. * w);
    assert!(observe(&blended).distance(offset - Vec3::Z * (12. * (1. + w))) < 0.01);
    replay
        .sim
        .try_apply_packet(HostPacket::SetBonePreview {
            actor_id: actor.clone(),
            bone_id: "hand.r".into(),
            rotation_quat: Some([1., 0., 0., 0.]),
        })
        .unwrap();
    let preview = replay.sim.step_observed(0.);
    assert!(observe(&preview).distance(offset + Vec3::Z * (12. * (1. + w))) < 0.01);
    replay.sim.seek_actor_time_ms(actor, "wave.r", 250).unwrap();
    let settled = replay.sim.step_observed(0.);
    assert!(settled.actor(actor).unwrap().transition.is_none());
    assert!(observe(&settled).distance(Vec3::new(1., 2., -39.)) < 0.01);
}

#[test]
fn scrub_replays_camera_and_parameter_history_without_leaking_later_overrides() {
    use voxlet_authoring::playback::{RecordedInputEvent, RecordedInputKind::*};
    let doc: Document =
        serde_json::from_str(include_str!("../../../examples/authoring/bust/entity.json")).unwrap();
    let bundle = doc.compile("solid").unwrap().bundle;
    let actor = doc.entity_id.as_str();
    let mut replay = Replay::new(&bundle);
    let event = |time_ms, seq, kind| RecordedInputEvent { time_ms, seq, kind };
    let events = [
        event(
            100,
            0,
            SetParam {
                actor_id: actor.into(),
                name: "blink".into(),
                value: 1.0,
            },
        ),
        event(
            0,
            1,
            CameraView {
                target: [0., 0., 2.],
                yaw_rad: 0.4,
                pitch_rad: 0.,
                ortho_height_voxels: 22.,
            },
        ),
        event(
            0,
            0,
            SeekClip {
                actor_id: actor.into(),
                clip_id: "turn_live".into(),
                time_ms: 900,
            },
        ),
        event(
            200,
            0,
            ClearParam {
                actor_id: actor.into(),
                name: "blink".into(),
            },
        ),
    ];
    for (time, value) in [(100, 1.0), (0, 0.0), (200, 0.0), (100, 1.0)] {
        let frame = replay.replay_inputs_to(time, &events).unwrap();
        assert_eq!(frame.frame.camera.yaw_rad, 0.4);
        let pose = frame.actor(actor).unwrap();
        assert_eq!(pose.sampled.unwrap().sampled_ms, 900. + f64::from(time));
        assert_eq!(
            pose.resolved_params
                .iter()
                .find(|p| p.id == "blink")
                .unwrap()
                .value,
            value
        );
    }
    // Legacy undeclared names are retained for agents and never drive the rig.
    let mut legacy = events.clone();
    if let SetParam { name, .. } = &mut legacy[0].kind {
        *name = "legacy".into();
    }
    let old = replay.replay_inputs_to(100, &legacy).unwrap();
    let params = &old.actor(actor).unwrap().resolved_params;
    assert!(params.iter().all(|p| p.id != "legacy"));
    assert_eq!(params.iter().find(|p| p.id == "blink").unwrap().value, 0.0);
    let mut bad = events.clone();
    if let SetParam { value, .. } = &mut bad[0].kind {
        *value = 2.0;
    }
    assert!(replay.replay_inputs_to(200, &bad).is_err());
    assert_eq!(replay.sim.time_ms, 100);
    assert!(replay
        .replay_inputs_to(100, &[events[0].clone(), events[0].clone()])
        .is_err());
}
