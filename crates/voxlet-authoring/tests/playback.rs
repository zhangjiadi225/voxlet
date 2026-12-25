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
