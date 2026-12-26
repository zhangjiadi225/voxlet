use voxlet_authoring::playback::{locate, Marker, MotionGoal, Replay};
use voxlet_compiler::entity::{Document, REST};

fn robot() -> Document {
    serde_json::from_str(include_str!(
        "../../../examples/authoring/inspector/entity.json"
    ))
    .unwrap()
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
