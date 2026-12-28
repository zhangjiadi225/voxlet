use crate::{agent_rt::tests::make_test_bundle, VoxletSimulation};
use std::collections::BTreeSet;
use voxlet_format::{ActorBehavior, SceneActorSpec};

#[test]
fn resident_roster_matches_full_reconciliation_without_rebuilding_rigs() {
    let mut initial = make_test_bundle();
    initial.rigs[0].bones[0].rest_offset = [3., 0., 0.];
    let mut fast = VoxletSimulation::new(initial.clone());
    let mut full = VoxletSimulation::new(initial.clone());
    let compiled = fast.compiled_rigs.as_ptr();
    let bones = fast.bundle.rigs[0].bones.as_ptr();
    let mut reconcile = |specs: Vec<SceneActorSpec>, reset: BTreeSet<String>| {
        for sim in [&mut fast, &mut full] {
            sim.step(73.25);
        }
        let mut next = initial.clone();
        next.actors.clone_from(&specs);
        full.reconcile_cast(next, &reset);
        fast.reconcile_actor_specs(specs, &reset);
        assert_eq!(fast.compiled_rigs.as_ptr(), compiled);
        assert_eq!(fast.bundle.rigs[0].bones.as_ptr(), bones);
        assert_eq!(fast.control_cursor(7), full.control_cursor(7));
        assert_eq!(fast.actor_lookup, full.actor_lookup);
        for spec in &full.bundle.actors {
            assert_eq!(
                fast.actor_transform(&spec.id),
                full.actor_transform(&spec.id)
            );
            let i = fast.actor_lookup[&spec.id];
            let (a, b) = (&fast.actors[i], &full.actors[i]);
            assert_eq!(a.visual_radius, b.visual_radius);
            assert_eq!(a.motion_seed, b.motion_seed);
            assert_eq!(a.clip_clock_ms, b.clip_clock_ms);
            assert_eq!(a.socket_parts, b.socket_parts);
        }
    };
    let mut hero = initial.actors[0].clone();
    let mut follower = hero.clone();
    follower.id = "sync".into();
    follower.behavior = ActorBehavior::Synced {
        group: "dance".into(),
        clip_id: "happy_jump".into(),
        phase_offset_ms: 15,
    };
    let mut third = hero.clone();
    third.id = "other".into();
    reconcile(vec![follower.clone(), hero.clone()], BTreeSet::new());
    hero.initial_yaw = 0.5;
    hero.initial_position = [4., 3., 2.];
    hero.scale = 1.5;
    reconcile(
        vec![hero.clone(), follower.clone(), third.clone()],
        BTreeSet::new(),
    );
    reconcile(
        vec![third.clone(), hero.clone(), follower.clone()],
        BTreeSet::from(["other".into()]),
    );
    reconcile(vec![hero.clone()], BTreeSet::new());
    reconcile(vec![third, follower, hero], BTreeSet::new());
}
