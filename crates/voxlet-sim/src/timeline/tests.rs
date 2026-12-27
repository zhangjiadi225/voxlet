use super::*;
use crate::{packet::HostPacket, VoxletSimulation};

#[test]
fn integer_requests_exclude_the_end_and_never_accumulate_truncation() {
    let times = sample_times(760, 20).unwrap().collect::<Vec<_>>();
    assert_eq!(times.len(), 16);
    assert_eq!(times.last(), Some(&750));
    let times = sample_times(1001, 30).unwrap().collect::<Vec<_>>();
    assert_eq!(&times[..4], &[0, 33, 66, 100]);
    assert_eq!(times[30], 1000);
    assert_eq!(sample_times(1000, 30).unwrap().last(), Some(966));
    assert!(sample_times(100, 0).is_err());
    assert!(sample_times(u64::MAX, u32::MAX).is_err());
}

#[test]
fn off_grid_and_endpoint_batches_run_once_in_source_order() {
    let events = [(0, 'a'), (75, 'c'), (75, 'b'), (100, 'd'), (101, 'e')];
    let mut cursor = Timeline::from_sorted(&events, |e| e.0).unwrap();
    let mut trace = Vec::new();
    for target in [0, 50, 100, 100] {
        for step in cursor.steps_to(target).unwrap() {
            trace.push((
                step.time_ms,
                step.dt_ms,
                step.events.iter().map(|e| e.1).collect::<String>(),
                step.present,
            ));
        }
    }
    assert_eq!(
        trace,
        [
            (0, 0, "a".to_owned(), true),
            (50, 50, "".to_owned(), true),
            (75, 25, "".to_owned(), false),
            (75, 0, "cb".to_owned(), false),
            (100, 25, "".to_owned(), false),
            (100, 0, "d".to_owned(), true),
            (100, 0, "".to_owned(), true),
        ]
    );
    assert!(cursor.steps_to(90).is_err());
    assert!(Timeline::from_sorted(&[9, 4], |t| *t).is_err());
    let deltas: Vec<_> = cursor.steps_to(221).unwrap().map(|s| s.dt_ms).collect();
    assert_eq!(deltas, [1, 0, 50, 50, 20]);
}

#[test]
fn the_same_action_has_the_same_age_at_common_sample_times() {
    for fps in [25, 50, 30] {
        let mut sim = VoxletSimulation::new(crate::agent_rt::tests::make_test_bundle());
        let mut timeline = Timeline::from_sorted(&[2560], |t| *t).unwrap();
        for target in sample_times(4401, fps).unwrap() {
            for step in timeline.steps_to(target).unwrap() {
                if !step.events.is_empty() {
                    sim.try_apply_packet(HostPacket::PlayActorClip {
                        actor_id: "pet_0".into(),
                        clip_id: "happy_jump".into(),
                    })
                    .unwrap();
                }
                let snap = if step.dt_ms == 0 {
                    sim.evaluate_snapshot()
                } else {
                    sim.step(step.dt_ms as f32)
                };
                if step.present {
                    assert_eq!(snap.time_ms, target);
                    if target >= 2560 {
                        assert_eq!(sim.actors[0].clip_clock_ms, (target - 2560) as f64);
                    }
                }
            }
        }
        assert_eq!(sim.actors[0].clip_clock_ms, 1840.);
    }
}

#[test]
fn delayed_marker_fires_once_at_the_action_age_across_different_sampling_rates() {
    use crate::packet::{ClipMarker, EngineEvent};
    for fps in [25, 50] {
        // The third start moves independently. The final case also crosses a frame.
        for start in [2560_u64, 3520, 2563] {
            let mut world = crate::agent_rt::tests::make_test_bundle();
            let action = world.rigs[0]
                .clips
                .iter_mut()
                .find(|c| c.id == "happy_jump")
                .unwrap();
            action.duration_ms = 2000;
            action.mode = voxlet_format::LoopMode::Hold;
            let mut sim = VoxletSimulation::new(world);
            sim.try_apply_packet(HostPacket::SetClipMarkers {
                actor_id: "pet_0".into(),
                clip_id: "happy_jump".into(),
                markers: Some(vec![ClipMarker {
                    name: "release".into(),
                    time_ms: 1840,
                }]),
            })
            .unwrap();
            let starts = [0, 1280, start];
            let mut timeline = Timeline::from_sorted(&starts, |t| *t).unwrap();
            let mut seen = Vec::new();
            for target in sample_times(5500, fps).unwrap() {
                for step in timeline.steps_to(target).unwrap() {
                    for &event_time in step.events {
                        sim.try_apply_packet(HostPacket::PlayActorClip {
                            actor_id: "pet_0".into(),
                            clip_id: if event_time == start {
                                "happy_jump"
                            } else {
                                "work_typing"
                            }
                            .into(),
                        })
                        .unwrap();
                    }
                    if step.dt_ms == 0 {
                        sim.evaluate_snapshot();
                    } else {
                        sim.step(step.dt_ms as f32);
                    }
                    for event in sim.drain_events() {
                        if let EngineEvent::ClipMarker { at_ms, name, .. } = event {
                            assert_eq!(name, "release");
                            seen.push((at_ms, target));
                        }
                    }
                }
            }
            let due = start + 1840;
            let interval = 1000 / u64::from(fps);
            assert_eq!(seen, [(due as f64, due.div_ceil(interval) * interval)]);
        }
    }
}

#[test]
fn each_burst_gets_one_fresh_evaluation_even_at_a_shared_boundary() {
    let mut sim = VoxletSimulation::new(crate::agent_rt::tests::make_test_bundle());
    let events = [(0, 2), (75, 3), (75, 5), (100, 7), (101, 11)];
    let mut timeline = Timeline::from_sorted(&events, |e| e.0).unwrap();
    let mut submitted = Vec::new();
    let mut last_frame_id = None;
    for target in sample_times(101, 20).unwrap() {
        for step in timeline.steps_to(target).unwrap() {
            for &(_, count) in step.events {
                sim.try_apply_packet(HostPacket::SpawnParticleBurst {
                    count,
                    origin: [0.; 3],
                    speed: 1.,
                    spread: 0.,
                    lifetime_sec: 1.,
                    gravity: 0.,
                    size: 1.,
                    color_rgba: [255; 4],
                    end_color_rgba: [0; 4],
                    emissive: 0.,
                    drag: 0.,
                    bounce: 0.,
                })
                .unwrap();
            }
            let frame = if step.dt_ms == 0 {
                sim.evaluate_snapshot()
            } else {
                sim.step(step.dt_ms as f32)
            };
            assert_ne!(last_frame_id, Some(frame.frame_id));
            last_frame_id = Some(frame.frame_id);
            for burst in frame.particle_bursts {
                assert_eq!(frame.dt_sec, 0.);
                submitted.push((frame.time_ms, burst.count, step.present));
            }
        }
    }
    assert_eq!(
        submitted,
        [(0, 2, true), (75, 3, false), (75, 5, false), (100, 7, true)]
    );
}
