use super::*;

fn loaded() -> VoxletEngineRuntime {
    let mut rt = VoxletEngineRuntime::new(64, 1);
    rt.load_vxc_bytes(&build_two_actor_bundle().encode_vxc().unwrap())
        .unwrap();
    rt
}

fn observe(rt: &mut VoxletEngineRuntime) -> Value {
    inspect(rt, json!({"op":"observeActors"}))
}

fn act(rt: &mut VoxletEngineRuntime, state: &Value, packets: Value) -> Value {
    inspect(
        rt,
        json!({"op":"act", "cursor":state["cursor"], "packets":packets}),
    )
}

fn spawn(id: &str, x: f32) -> Value {
    json!({"cmd":"spawnActor","actor_id":id,"template_id":"actor_a",
           "position":[x, 0., 3.],"yaw":0.25})
}

#[test]
fn an_edit_invalidates_only_downstream_follow_and_contact_samples() {
    let mut bundle = build_two_actor_bundle();
    for id in ["ink", "unrelated"] {
        let mut actor = bundle.actors[1].clone();
        actor.id = id.into();
        bundle.actors.push(actor);
    }
    bundle.environment.interactions = serde_json::from_value(json!({
        "follows": [{"source":{"actor":"actor_a","part":"body_a"},"target":{"actor":"actor_b"}}],
        "contacts": [{"source":{"actor":"actor_b"},"target":{"actor":"ink"},"radius":2,
            "response":{"actor":"ink","action":"dance_b"}}]
    }))
    .unwrap();
    let mut rt = VoxletEngineRuntime::new(64, 1);
    rt.load_vxc_bytes(&bundle.encode_vxc().unwrap()).unwrap();
    rt.step_deterministic(0.).unwrap();
    for id in ["actor_a", "actor_b", "ink", "unrelated"] {
        assert!(rt.actor_sample(id).is_some());
    }
    rt.receive_packet(
        r#"{"cmd":"setActorTransform","actor_id":"actor_a","position":[12,0,0],"yaw":0}"#,
    )
    .unwrap();
    for id in ["actor_a", "actor_b", "ink"] {
        assert!(rt.actor_sample(id).is_none(), "stale pose for {id}");
        assert_eq!(
            inspect(
                &mut rt,
                json!({"op":"actorPose","actorId":id,"surfaceId":""})
            )["ok"],
            false
        );
    }
    assert!(rt.actor_sample("unrelated").is_some());
    rt.step_deterministic(0.).unwrap();
    assert!(rt.actor_sample("actor_b").is_some());
    assert!(rt.actor_sample("ink").is_some());
    rt.receive_packet(r#"{"cmd":"playActorClip","actor_id":"ink","clip_id":"dance_b"}"#)
        .unwrap();
    assert!(rt.actor_sample("ink").is_none());
    assert!(rt.actor_sample("actor_b").is_some());
    assert!(rt.actor_sample("actor_a").is_some());
}

#[test]
fn observation_is_selective_and_never_ticks_or_requires_a_frame() {
    let mut rt = VoxletEngineRuntime::new(64, 1);
    assert_eq!(observe(&mut rt)["reason"], "noScene");
    assert!(rt.receive_packet(&spawn("stale", 1.).to_string()).is_err());
    rt.load_vxc_bytes(&build_two_actor_bundle().encode_vxc().unwrap())
        .unwrap();
    let snapshot = observe(&mut rt);
    assert_eq!(snapshot["timeMs"], 0);
    assert_eq!(snapshot["actors"].as_array().unwrap().len(), 2);
    assert!(snapshot["actors"][0].get("clips").is_none());
    let selected = inspect(
        &mut rt,
        json!({
            "op":"observeActors", "actorIds":["actor_b","actor_a"], "catalog":true
        }),
    );
    assert_eq!(selected["actors"][0]["id"], "actor_b");
    assert_eq!(selected["actors"][1]["clips"], json!(["idle_a"]));
    assert_eq!(selected["actors"][1]["bones"], json!(["body_a"]));
    assert_eq!(selected["actors"][1]["parameters"], json!([]));
    assert_eq!(selected["actors"][1]["controllable"], true);
    assert_eq!(selected["actors"][1]["state"], "idle");
    assert_eq!(selected["cursor"], snapshot["cursor"]);
    for ids in [
        json!(["actor_a", "actor_a"]),
        json!(["*"]),
        json!(["unknown"]),
    ] {
        assert_eq!(
            inspect(&mut rt, json!({"op":"observeActors","actorIds":ids}))["ok"],
            false
        );
    }
    assert_eq!(
        inspect(&mut rt, json!({"op":"observeActors","actorIds":[]}))["actors"],
        json!([])
    );
    assert_eq!(observe(&mut rt), snapshot);
    assert!(rt.observed.is_none());
}

#[test]
fn all_targets_are_checked_before_writes_and_only_host_commands_can_change_membership() {
    let mut rt = loaded();
    let snapshot = observe(&mut rt);
    let movement =
        json!({"cmd":"setActorTransform","actor_id":"actor_a","position":[3,2,1],"yaw":1});
    for invalid in [
        json!({"cmd":"setPaused","paused":true}),
        json!({"cmd":"setAgentState","actor_id":"*","state":"coding"}),
        json!({"cmd":"playActorClip","actor_id":"actor_a","clip_id":"missing"}),
        json!({"cmd":"playActorSequence","actor_id":"actor_a","clips":["idle_a","missing"]}),
        json!({"cmd":"setAgentParam","actor_id":"actor_b","name":"private","value":1}),
        json!({"cmd":"clearAgentParam","actor_id":"actor_b","name":"private"}),
        json!({"cmd":"resetActorTransform","actor_id":"gone"}),
        spawn("extra", 1.),
    ] {
        let rejected = act(&mut rt, &snapshot, json!([movement, invalid]));
        assert_eq!(rejected["ok"], false, "{rejected}");
        assert_eq!(rejected["failedIndex"], 1, "{rejected}");
        assert_eq!(rejected["receipts"], json!([]));
        assert_eq!(observe(&mut rt), snapshot);
    }
    let written = act(
        &mut rt,
        &snapshot,
        json!([movement,movement,
            {"cmd":"setAgentState","actor_id":"actor_b","state":"thinking"}
        ]),
    );
    assert_eq!(written["complete"], true, "{written}");
    assert_eq!(written["accepted"], 3);
    assert_eq!(written["applied"], 2);
    assert_eq!(written["receipts"][1]["targets"][0]["status"], "unchanged");
    let updated = observe(&mut rt);
    assert_eq!(updated["actors"][0]["position"], json!([3., 2., 1.]));
    assert_eq!(updated["actors"][1]["state"], "thinking");
    assert_eq!(updated["cursor"], written["cursor"]);
    assert_eq!(updated["timeMs"], snapshot["timeMs"]);
    assert_eq!(
        act(&mut rt, &snapshot, json!([movement]))["reason"],
        "staleState"
    );
}

#[test]
fn cursors_expire_on_pass_playback_override_reload_and_across_mounts() {
    let mut rt = loaded();
    let mut second = loaded();
    let first = observe(&mut rt);
    assert_eq!(act(&mut second, &first, json!([]))["reason"], "staleState");
    rt.step_deterministic(0.).unwrap();
    assert_eq!(act(&mut rt, &first, json!([]))["complete"], true);
    assert_eq!(act(&mut rt, &first, json!([]))["reason"], "staleState");
    let passed = observe(&mut rt);
    rt.step_deterministic(15.).unwrap();
    assert_eq!(act(&mut rt, &passed, json!([]))["reason"], "staleState");
    let stepped = observe(&mut rt);
    rt.receive_packet(r#"{"cmd":"setPaused","paused":true}"#)
        .unwrap();
    assert_eq!(act(&mut rt, &stepped, json!([]))["reason"], "staleState");
    rt.load_vxc_bytes(&build_two_actor_bundle().encode_vxc().unwrap())
        .unwrap();
    assert_eq!(act(&mut rt, &first, json!([]))["reason"], "staleState");
}

#[test]
fn removing_a_peer_keeps_live_clocks_pose_preview_and_draw_order() {
    let mut rt = loaded();
    rt.receive_packet(r#"{"cmd":"setAgentState","actor_id":"actor_a","state":"thinking"}"#)
        .unwrap();
    rt.step_deterministic(80.).unwrap();
    for (id, x) in [("earlier", 2.), ("later", 5.)] {
        rt.receive_packet(&spawn(id, x).to_string()).unwrap();
    }
    let roster = observe(&mut rt);
    assert_eq!(roster["actors"][2]["clockMs"], 0.);
    assert_eq!(roster["actors"][2]["state"], "idle");
    assert_eq!(roster["actors"][2]["spawned"], true);
    assert_ne!(roster["actors"][0]["clockMs"], 0.);
    rt.receive_packet(r#"{"cmd":"setBonePreview","actor_id":"later","bone_id":"body_a","rotation_quat":[0,0,1,0]}"#).unwrap();
    let before = rt.sim.as_ref().unwrap().peek_observed();
    rt.set_actor_inspection_target("earlier");
    rt.receive_packet(r#"{"cmd":"despawnActor","actor_id":"earlier"}"#)
        .unwrap();
    let after = rt.sim.as_ref().unwrap().peek_observed();
    for id in ["actor_a", "actor_b", "later"] {
        let first = before.actor(id).unwrap();
        let last = after.actor(id).unwrap();
        assert_eq!(last.clock_ms, first.clock_ms);
        assert_eq!(last.root, first.root);
        assert_eq!(last.bones, first.bones);
    }
    let meta: Value = serde_json::from_str(&rt.inspection_meta_json()).unwrap();
    assert_eq!(meta["actorId"], "actor_a");
    assert_eq!(meta["actors"][2]["id"], "later");
    assert_eq!(meta["sceneStats"]["cards"], 2);
    assert!(rt
        .receive_packet(r#"{"cmd":"despawnActor","actor_id":"actor_a"}"#)
        .is_err());
    assert!(rt.receive_packet(&spawn("later", 7.).to_string()).is_err());
    rt.receive_packet(&spawn("earlier", 7.).to_string())
        .unwrap();
    assert_eq!(act(&mut rt, &roster, json!([]))["reason"], "staleState");
    rt.receive_packet(r#"{"cmd":"seekTimeMs","time_ms":50}"#)
        .unwrap();
    rt.receive_packet(r#"{"cmd":"despawnActor","actor_id":"later"}"#)
        .unwrap();
    let reset = observe(&mut rt);
    assert_eq!(reset["actors"][2]["position"], json!([7., 0., 3.]));
    rt.limits.max_actors = 3;
    assert!(rt
        .receive_packet(&spawn("too_many", 9.).to_string())
        .is_err());
    assert_eq!(observe(&mut rt), reset);
}

#[test]
fn a_lower_priority_sequence_is_skipped_and_the_host_owns_marker_delivery() {
    let mut rt = loaded();
    rt.receive_packet(r#"{"cmd":"setClipMarkers","actor_id":"actor_a","clip_id":"idle_a","markers":[{"name":"beat","time_ms":100}]}"#).unwrap();
    let initial = observe(&mut rt);
    let play = json!({"cmd":"playActorSequence","actor_id":"actor_a","clips":["idle_a","idle_a"],"priority":3});
    assert_eq!(act(&mut rt, &initial, json!([play]))["complete"], true);
    let playing = observe(&mut rt);
    assert_eq!(
        playing["actors"][0]["sequence"],
        json!({"index":0,"length":2,"priority":3})
    );
    rt.step_deterministic(0.).unwrap();
    let lower = act(
        &mut rt,
        &playing,
        json!([
            {"cmd":"playActorSequence","actor_id":"actor_a","clips":["idle_a"],"priority":1}
        ]),
    );
    assert_eq!(lower["complete"], false);
    assert_eq!(lower["applied"], 0);
    assert!(rt.actor_sample("actor_a").is_some());
    assert_eq!(
        lower["receipts"][0]["targets"][0]["reason"],
        "lower_priority"
    );
    assert_eq!(observe(&mut rt)["actors"], playing["actors"]);
    let events: Vec<Value> = serde_json::from_str(&rt.step_deterministic(130.).unwrap()).unwrap();
    let markers: Vec<_> = events
        .iter()
        .filter(|e| e["event"] == "clipMarker")
        .collect();
    assert_eq!(markers.len(), 1);
    assert_eq!(markers[0]["at_ms"], 100.);
    assert_eq!(rt.step_deterministic(0.).unwrap(), "[]");
}

#[test]
fn preflight_reads_live_parameter_ranges_without_issuing_a_command() {
    let mut rt = VoxletEngineRuntime::new(64, 1);
    rt.load_vxc_bytes(&two_actor_view_morph_scene()).unwrap();
    let catalog = json!({"op":"observeActors","catalog":true});
    let initial = inspect(&mut rt, catalog.clone());
    let param = &initial["actors"][0]["parameters"][0];
    assert_eq!(param["id"], "blink");
    assert_eq!(param["value"], 0.25);
    assert_eq!(param["source"], "default");
    let change = json!({"cmd":"setAgentParam","actor_id":"hero_0","name":"blink","value":0.75});
    let probe = json!({"op":"checkActions","cursor":initial["cursor"],"packets":[change]});
    assert_eq!(inspect(&mut rt, probe.clone())["ok"], true);
    assert_eq!(initial, inspect(&mut rt, catalog.clone()));
    let mut invalid = probe.clone();
    invalid["packets"][0]["value"] = json!(1.5);
    assert_eq!(inspect(&mut rt, invalid)["failedIndex"], 0);
    assert_eq!(act(&mut rt, &initial, json!([change]))["applied"], 1);
    assert_eq!(inspect(&mut rt, probe)["reason"], "staleState");
    let updated = inspect(&mut rt, catalog);
    assert_eq!(updated["actors"][0]["parameters"][0]["value"], 0.75);
    assert_eq!(
        updated["actors"][0]["parameters"][0]["source"],
        "host_override"
    );
    assert_eq!(updated["actors"][1]["parameters"][0]["value"], 0.25);
}

#[test]
fn placement_scale_and_existing_bubbles_match_even_before_the_next_tick() {
    let mut rt = loaded();
    rt.receive_packet(
        r#"{"cmd":"setSecondaryMotion","enabled":false,"breathing_amp":0,"sway_amp":0}"#,
    )
    .unwrap();
    rt.receive_packet(
        r#"{"cmd":"setSpeechBubble","actor_id":"actor_a","text":"here","duration_ms":800}"#,
    )
    .unwrap();
    rt.receive_packet(
        r#"{"cmd":"setActorTransform","actor_id":"actor_a","position":[1,2,3],"yaw":0,"scale":2}"#,
    )
    .unwrap();
    rt.receive_packet(
        r#"{"cmd":"setActorTransform","actor_id":"actor_a","position":[4,5,6],"yaw":0}"#,
    )
    .unwrap();
    rt.receive_packet(&spawn("peer", 12.).to_string()).unwrap();
    rt.step_deterministic(0.).unwrap();
    let observed = rt.observed.as_ref().unwrap();
    assert_eq!(observed.actor("actor_a").unwrap().root.x_axis.x, 2.);
    assert_eq!(
        observed
            .actor("peer")
            .unwrap()
            .root
            .x_axis
            .truncate()
            .length()
            .round(),
        1.
    );
    let sim = rt.sim.as_ref().unwrap();
    assert_eq!(sim.bundle.actors[0].scale, 1.);
    assert_eq!(sim.actor_transform("actor_a"), Some(([4., 5., 6.], 0., 2.)));
    assert_eq!(sim.active_speech_bubbles()[0].world_pos, [4., 5., 26.]);
    assert_eq!(sim.active_speech_bubbles()[0].remaining_ms, 800);
    let before = observe(&mut rt);
    let bad = json!({"cmd":"setActorTransform","actor_id":"actor_a","position":[0,0,0],"yaw":0,"scale":0});
    assert_eq!(act(&mut rt, &before, json!([bad]))["ok"], false);
    assert_eq!(observe(&mut rt), before);
    rt.receive_packet(r#"{"cmd":"resetActorTransform","actor_id":"actor_a"}"#)
        .unwrap();
    assert_eq!(observe(&mut rt)["actors"][0]["scale"], 1.);
}

#[test]
fn spawning_uses_the_configured_default_but_never_the_templates_pending_state() {
    let mut rt = loaded();
    rt.receive_packet(
        &json!({
            "cmd":"setAgentStateMachine",
            "spec":{"default_state":"thinking","rules":[
                {"state":"thinking","clip_id":"idle_a","motion_boost":1.5,"transition_ms":90}
            ]}
        })
        .to_string(),
    )
    .unwrap();
    rt.receive_packet(r#"{"cmd":"setAgentState","actor_id":"actor_a","state":"talking"}"#)
        .unwrap();
    rt.receive_packet(&spawn("peer", 3.).to_string()).unwrap();
    let snapshot = observe(&mut rt);
    assert_eq!(snapshot["actors"][0]["state"], "talking");
    assert_eq!(snapshot["actors"][2]["state"], "thinking");
    assert_eq!(
        rt.sim
            .as_ref()
            .unwrap()
            .actor_agent_state("peer")
            .unwrap()
            .motion_boost,
        1.5
    );
}

#[test]
fn observed_frame_and_control_refer_to_one_scene_but_have_different_owners() {
    let mut rt = loaded();
    rt.receive_packet(
        r#"{"cmd":"setSecondaryMotion","enabled":false,"breathing_amp":0,"sway_amp":0}"#,
    )
    .unwrap();
    rt.step_deterministic(30.).unwrap();
    let initial_frame = rt.observed.as_ref().unwrap().frame.frame_id;
    let initial = observe(&mut rt);
    let change = json!({"cmd":"setActorTransform","actor_id":"actor_a","position":[2,3,4],"yaw":0});
    assert_eq!(act(&mut rt, &initial, json!([change]))["ok"], true);
    assert!(rt.actor_sample("actor_a").is_none());
    assert!(rt.actor_sample("actor_b").is_some());
    assert_eq!(rt.observed.as_ref().unwrap().frame.frame_id, initial_frame);
    assert_eq!(
        observe(&mut rt)["actors"][0]["position"],
        json!([2., 3., 4.])
    );
    rt.step_deterministic(0.).unwrap();
    let sample = rt.actor_sample("actor_a").unwrap();
    let view = super::super::observation::frame_json(
        &rt.sim.as_ref().unwrap().bundle,
        &sample.frame,
        &sample.actors,
        glam::Mat4::IDENTITY,
        rt.load_generation,
    );
    assert_eq!(view["actors"][0]["position"], json!([2., 3., 4.]));
    assert_eq!(view["actors"][0]["bones"][0]["id"], "body_a");
    // The card is blending from frame 0 to frame 1. The target index is reported.
    assert_eq!(view["actors"][0]["cards"], json!([1]));
    assert_eq!(sample.frame.card_instances[0].prev_frame_index, 0);
    assert!(sample.frame.card_instances[0].frame_blend > 0.);
    assert_eq!(view["timeMs"], 30);
    assert_eq!(view["loadGeneration"], rt.load_generation);
}

#[test]
fn timed_placement_respects_scene_clock_replaces_targets_and_never_edits_the_template() {
    let mut rt = loaded();
    rt.receive_packet(r#"{"cmd":"setPaused","paused":true}"#)
        .unwrap();
    rt.receive_packet(r#"{"cmd":"setTimeScale","scale":2}"#)
        .unwrap();
    let start = observe(&mut rt);
    let packet = json!({"cmd":"setActorTransform","actor_id":"actor_a",
        "position":[12,0,4],"yaw":1,"scale":3,"duration_ms":400});
    let mut bad = packet.clone();
    bad["scale"] = Value::Null;
    assert_eq!(act(&mut rt, &start, json!([bad]))["ok"], false);
    assert_eq!(
        inspect(
            &mut rt,
            json!({
                "op":"checkActions","cursor":start["cursor"],"packets":[packet]
            })
        )["ok"],
        true
    );
    assert_eq!(observe(&mut rt), start);
    let result = act(&mut rt, &start, json!([packet]));
    assert_eq!(result["receipts"][0]["targets"][0]["status"], "queued");
    let queued = observe(&mut rt);
    assert_eq!(
        queued["actors"][0]["position"],
        start["actors"][0]["position"]
    );
    assert_eq!(queued["actors"][0]["movement"]["remainingMs"], 400.);
    rt.step_and_render(100.).unwrap();
    assert_eq!(observe(&mut rt), queued);
    rt.step_deterministic(100.).unwrap();
    let middle = observe(&mut rt);
    let state = &middle["actors"][0];
    assert_eq!(middle["paused"], true);
    assert_eq!(middle["timeMs"], 200);
    assert_eq!(state["position"][0], 0.);
    assert_eq!(state["scale"], 2.);
    assert!((state["yaw"].as_f64().unwrap() - 0.5).abs() < 1e-5);
    assert_eq!(state["movement"]["remainingMs"], 200.);
    assert_eq!(
        act(&mut rt, &queued, json!([packet]))["reason"],
        "staleState"
    );
    let turn = json!({"cmd":"setActorTransform","actor_id":"actor_a",
        "position":[2,3,4],"yaw":0.75,"duration_ms":100});
    assert_eq!(act(&mut rt, &middle, json!([turn]))["complete"], true);
    rt.step_deterministic(50.).unwrap();
    let arrived = observe(&mut rt);
    assert_eq!(arrived["actors"][0]["position"], json!([2., 3., 4.]));
    assert_eq!(arrived["actors"][0]["scale"], 2.);
    assert!(arrived["actors"][0].get("movement").is_none());
    let reset = json!({"cmd":"resetActorTransform","actor_id":"actor_a"});
    assert_eq!(act(&mut rt, &arrived, json!([packet, reset]))["applied"], 2);
    rt.step_deterministic(300.).unwrap();
    let restored = observe(&mut rt);
    assert_eq!(
        restored["actors"][0]["position"],
        start["actors"][0]["position"]
    );
    assert_eq!(restored["actors"][0]["scale"], start["actors"][0]["scale"]);
    assert!(restored["actors"][0].get("movement").is_none());
}

#[test]
fn stationary_take_freezes_placement_and_rolls_back_an_unsuccessful_replay() {
    let mut rt = loaded();
    let sim = rt.sim.as_mut().unwrap();
    sim.try_apply_packet(voxlet_sim::packet::HostPacket::SetSpeechBubble {
        actor_id: "actor_a".into(),
        text: "mark".into(),
        emoji: None,
        duration_ms: 500,
    })
    .unwrap();
    let base = sim.evaluate_rendered();
    let initial = sim.capture_take(&base, "actor_a").unwrap();
    assert!(initial.placement.is_none());
    let command = |x: f32, duration_ms: u32| voxlet_sim::packet::HostPacket::SetActorTransform {
        actor_id: "actor_a".into(),
        position: [x, 2., 0.],
        yaw: 0.5,
        scale: Some(2.),
        duration_ms,
    };
    sim.try_apply_packet(command(12., 200)).unwrap();
    sim.paused = false;
    let sample = sim.step_rendered(100.);
    let midpoint = sim.actor_transform("actor_a").unwrap();
    sim.try_apply_packet(command(30., 0)).unwrap();
    let take = sim.capture_take(&sample, "actor_a").unwrap();
    assert_eq!(take.placement.unwrap().position, midpoint.0);
    sim.try_apply_packet(command(50., 100)).unwrap();
    let before = sim.control_actor("actor_a", false).unwrap();
    let version = sim.control_cursor(1);
    assert!(sim
        .replay_take("actor_a", &take, |_, frame| {
            assert_eq!(
                frame.frame.speech_bubbles[0].world_pos,
                sample.frame.speech_bubbles[0].world_pos
            );
            Err("surfaceUnavailable".into())
        })
        .is_err());
    assert_eq!(sim.control_actor("actor_a", false).unwrap(), before);
    assert_eq!(sim.control_cursor(1), version);
    assert_eq!(sim.active_speech_bubbles()[0].world_pos[0], 30.);
    let mut bad = take.clone();
    bad.placement.as_mut().unwrap().scale = 0.;
    assert!(sim.replay_take("actor_a", &bad, |_, _| Ok(())).is_err());
    assert_eq!(sim.control_actor("actor_a", false).unwrap(), before);
    let replayed = sim.replay_take("actor_a", &take, |_, _| Ok(())).unwrap();
    assert_eq!(sim.actor_transform("actor_a"), Some(midpoint));
    assert_eq!(
        replayed.actor("actor_a").unwrap().root,
        sample.actor("actor_a").unwrap().root
    );
    assert!(sim
        .control_actor("actor_a", false)
        .unwrap()
        .get("movement")
        .is_none());
    sim.replay_take("actor_a", &initial, |_, _| Ok(())).unwrap();
    assert_eq!(sim.actor_transform("actor_a").unwrap().0[0], -12.);
}

#[test]
fn no_surface_frame_keeps_last_submission_and_one_shot_inputs() {
    use super::super::observation::Presentation;
    use voxlet_sim::{ParticleBurst, ParticleParams};
    let mut rt = loaded();
    rt.step_deterministic(0.).unwrap();
    let presented = rt.observed.as_ref().unwrap().frame.frame_id;
    rt.receive_packet(
        r#"{"cmd":"setActorTransform","actor_id":"actor_a","position":[12,0,0],"yaw":1}"#,
    )
    .unwrap();
    let burst = ParticleBurst {
        count: 3,
        params: ParticleParams {
            origin: [0.; 3],
            speed: 1.,
            spread: 0.,
            lifetime_sec: 1.,
            gravity: 0.,
            size: 2.,
            color_rgba: [255; 4],
            end_color_rgba: [0; 4],
            emissive: 0.,
            drag: 0.,
            bounce: 0.,
        },
    };
    rt.sim.as_mut().unwrap().spawn_particle_burst(burst);
    let rejected = rt.sim.as_mut().unwrap().evaluate_rendered();
    assert!(rt
        .finish_rendered(rejected, Err("composition failed".into()))
        .is_err());
    let skipped = rt.sim.as_mut().unwrap().evaluate_rendered();
    assert_eq!(skipped.frame.particle_bursts, [burst]);
    assert!(rt
        .finish_rendered(skipped, Ok(Presentation::Skipped))
        .unwrap()
        .is_none());
    assert_eq!(
        rt.actor_sample("actor_b").unwrap().frame.frame_id,
        presented
    );
    assert!(rt.actor_sample("actor_a").is_none());
    rt.step_deterministic(0.).unwrap();
    assert_eq!(
        rt.actor_sample("actor_a").unwrap().frame.particle_bursts,
        [burst]
    );
    rt.step_deterministic(0.).unwrap();
    assert!(rt
        .actor_sample("actor_a")
        .unwrap()
        .frame
        .particle_bursts
        .is_empty());
}

#[test]
fn a_new_slot_does_not_inherit_the_old_occupants_frame() {
    let mut rt = loaded();
    rt.set_actor_inspection_target("future");
    assert!(rt.frame_deltas.is_empty());
    rt.receive_packet(&spawn("future", 1.).to_string()).unwrap();
    assert_eq!(rt.frame_deltas, vec![0, 1]);
    rt.step_deterministic(85.).unwrap();
    rt.receive_packet(&spawn("peer", 4.).to_string()).unwrap();
    let old = rt.sim.as_ref().unwrap().peek_observed();
    rt.receive_packet(r#"{"cmd":"despawnActor","actor_id":"future"}"#)
        .unwrap();
    let sim = rt.sim.as_ref().unwrap();
    let current = sim.peek_observed();
    assert_ne!(old.frame.roster_revision, current.frame.roster_revision);
    assert_eq!(
        sim.actor_playback_at("peer", Some(&old))
            .unwrap()
            .sample
            .requested_ms,
        0.
    );
    assert!(matches!(sim.capture_take(&old,"peer"),Err(reason) if reason=="staleSample"));
}

#[test]
fn scene_seek_reanchors_active_speech_without_waiting_for_a_tick() {
    let mut rt = loaded();
    rt.receive_packet(
        r#"{"cmd":"setSpeechBubble","actor_id":"actor_a","text":"hello","duration_ms":250}"#,
    )
    .unwrap();
    rt.receive_packet(
        r#"{"cmd":"setActorTransform","actor_id":"actor_a","position":[22,0,0],"yaw":0}"#,
    )
    .unwrap();
    rt.receive_packet(r#"{"cmd":"seekTimeMs","time_ms":0}"#)
        .unwrap();
    let bubble = &rt.sim.as_ref().unwrap().active_speech_bubbles()[0];
    assert_eq!(bubble.world_pos[0], -12.);
    assert_eq!(bubble.remaining_ms, 250);
}

#[test]
fn effect_inspection_fails_explicitly_without_the_renderer_and_never_consumes_a_turn() {
    let mut rt = loaded();
    let start = observe(&mut rt);
    let reply = inspect(&mut rt, json!({"op":"effect","command":{"op":"clear"}}));
    assert_eq!(reply["ok"], false);
    assert_eq!(reply["reason"], "effects require an attached renderer");
    assert_eq!(
        inspect(&mut rt, json!({"op":"effect","command":{"op":"clock"}}))["ok"],
        false
    );
    assert_eq!(start, observe(&mut rt));
}

#[test]
fn nearby_uses_live_roots_filters_before_the_limit_and_never_ticks() {
    let mut rt = loaded();
    for (id, x) in [
        ("outside", 6.),
        ("right", 4.),
        ("left", -4.),
        ("closer", 0.),
    ] {
        rt.receive_packet(&spawn(id, x).to_string()).unwrap();
    }
    rt.receive_packet(
        r#"{"cmd":"setActorTransform","actor_id":"actor_a","position":[0,0,0],"yaw":0}"#,
    )
    .unwrap();
    let initial = observe(&mut rt);
    let mut query = json!({"op":"observeActors","actorIds":["actor_a","outside","left","right"],
        "near":{"actorId":"actor_a","radius":5,"limit":1},"catalog":true});
    let nearby = inspect(&mut rt, query.clone());
    assert_eq!(nearby["cursor"], initial["cursor"]);
    assert_eq!(nearby["actors"].as_array().unwrap().len(), 1);
    assert_eq!(nearby["actors"][0]["id"], "left");
    assert_eq!(nearby["actors"][0]["distance"], 5.);
    assert_eq!(nearby["actors"][0]["clips"], json!(["idle_a"]));
    query.as_object_mut().unwrap().remove("actorIds");
    let closest = inspect(&mut rt, query.clone());
    assert_eq!(closest["actors"][0]["id"], "closer");
    assert_eq!(closest["actors"][0]["distance"], 3.);
    for invalid in [
        json!({"actorIds":null}),
        json!({"near":null}),
        json!({"near":{"actorId":"actor_a","radius":5,"limit":null}}),
        json!({"near":{"actorId":"actor_a","radius":-1}}),
        json!({"near":{"actorId":"*","radius":5}}),
        json!({"near":{"actorId":"missing","radius":2}}),
    ] {
        let mut cmd = invalid;
        cmd["op"] = json!("observeActors");
        assert_eq!(inspect(&mut rt, cmd)["ok"], false);
    }
    assert_eq!(observe(&mut rt), initial);
    assert!(rt.observed.is_none());
}

#[test]
fn observed_empty_socket_includes_rotated_and_scaled_world_axes() {
    let mut bundle = build_two_actor_bundle();
    bundle.rigs[0].sockets.push(
        serde_json::from_value(json!({
            "id":"tip","label":"Tip","bone_id":"body_a",
            "local_offset":[1.,0.,0.],"local_scale":[0.5,1.,1.]
        }))
        .unwrap(),
    );
    let mut sim = voxlet_sim::VoxletSimulation::new(bundle);
    sim.secondary_motion_enabled = false;
    sim.try_apply_packet(voxlet_sim::packet::HostPacket::SetActorTransform {
        actor_id: "actor_a".into(),
        position: [10., 0., 2.],
        yaw: std::f32::consts::FRAC_PI_2,
        scale: Some(2.),
        duration_ms: 0,
    })
    .unwrap();
    let observed = sim.evaluate_rendered();
    let pose = observed.actor("actor_a").unwrap();
    let t = pose.socket_transform(0).unwrap();
    assert!(t
        .w_axis
        .truncate()
        .abs_diff_eq(glam::Vec3::new(10., 2., 2.), 1e-5));
    assert!(t.x_axis.truncate().abs_diff_eq(glam::Vec3::Y, 1e-5));
    assert!(pose.socket_transform(1).is_none());
    let view = super::super::observation::frame_json(
        &sim.bundle,
        &observed.frame,
        &observed.actors,
        glam::Mat4::IDENTITY,
        1,
    );
    let socket = &view["actors"][0]["sockets"][0];
    assert_eq!(socket["id"], "tip");
    assert_eq!(socket["position"], socket["logicalPosition"]);
    assert_eq!(socket["worldFromSocket"], json!(t.to_cols_array()));
}

#[test]
fn session_host_commands_use_one_actor_one_cursor_and_confirm_resolved_inputs() {
    let mut rt = loaded();
    rt.step_deterministic(125.).unwrap();
    let before = observe(&mut rt);
    let joint = json!({"bone_id":"body_a","axis":[0,0,2],"initial_deg":10,"rest_deg":0,
        "max_deg":15,"frequency_hz":3,"damping_ratio":0.5});
    let edit = json!({"cmd":"setActorJointSprings","joints":[joint]});
    let request = |op: &str, id: &str, change: &Value| {
        json!({
            "op":op,"cursor":before["cursor"],"actorId":id,"edit":change,
        })
    };
    for change in [
        json!({"cmd":"setLayerFrame","part":"body_a"}),
        json!({"cmd":"setLayerFrame","part":"*","frame":null}),
        json!({"cmd":"despawnActor","actor_id":"actor_b"}),
        json!({"cmd":"setActorJointSprings","joints":[joint],"actor_id":"actor_b"}),
        json!({"cmd":"setActorJointSprings","joints":[joint,joint]}),
        json!({"cmd":"setActorPoseLayers","layers":[],"actorId":"actor_b"}),
        json!({"cmd":"setActorPoseLayers","layers":[{"root_bone_id":"body_b","clip_id":"idle_a","weight":1}]}),
    ] {
        for op in ["checkSessionEdit", "applySessionEdit"] {
            assert_eq!(
                inspect(&mut rt, request(op, "actor_a", &change))["ok"],
                false,
                "{change}"
            );
        }
    }
    for id in ["*", "", "actor_b", "unknown"] {
        assert_eq!(
            inspect(&mut rt, request("applySessionEdit", id, &edit))["ok"],
            false
        );
    }
    let mut packet = edit.clone();
    packet["actor_id"] = json!("actor_a");
    assert_eq!(act(&mut rt, &before, json!([packet]))["ok"], false);
    let check = inspect(&mut rt, request("checkSessionEdit", "actor_a", &edit));
    assert_eq!(check, json!({"ok":true,"cursor":before["cursor"]}));
    assert_eq!(observe(&mut rt), before);
    let applied = inspect(&mut rt, request("applySessionEdit", "actor_a", &edit));
    assert_eq!(applied["ok"], true, "{applied}");
    assert_eq!(applied["actorId"], "actor_a");
    assert_eq!(applied["timeMs"], 125);
    assert_eq!(applied["edit"]["joints"][0]["start_ms"], 125);
    assert_eq!(applied["edit"]["joints"][0]["velocity_deg_s"], 0.);
    assert_ne!(applied["cursor"], before["cursor"]);
    assert!(rt.actor_sample("actor_a").is_none());
    assert!(rt.actor_sample("actor_b").is_some());
    assert_eq!(
        inspect(&mut rt, request("applySessionEdit", "actor_a", &edit))["reason"],
        "staleState"
    );
    let clear = inspect(
        &mut rt,
        json!({"op":"applySessionEdit","cursor":applied["cursor"],
        "actorId":"actor_a","edit":{"cmd":"setActorPoseLayers","layers":[]}}),
    );
    assert_eq!(
        clear["edit"],
        json!({"cmd":"setActorPoseLayers","layers":[]})
    );
}

#[test]
fn advance_session_matches_manual_steps_and_drains_exactly_one_event_batch() {
    let mut replay = loaded();
    let mut normal = loaded();
    for rt in [&mut replay, &mut normal] {
        rt.receive_packet(r#"{"cmd":"setPaused","paused":true}"#)
            .unwrap();
        rt.receive_packet(r#"{"cmd":"setClipMarkers","actor_id":"actor_a","clip_id":"idle_a","markers":[{"name":"beat","time_ms":100}]}"#).unwrap();
    }
    let mut beats = 0;
    for dt in [0., 25.25, 75., 0., 12.5] {
        let cursor = observe(&mut replay)["cursor"].clone();
        let revision = replay.session_revision;
        let events = replay.advance_session(dt).unwrap();
        assert_eq!(events, normal.step_deterministic(dt).unwrap());
        let batch: Vec<Value> = serde_json::from_str(&events).unwrap();
        beats += batch.iter().filter(|e| e["event"] == "clipMarker").count();
        assert_eq!(replay.drain_events_json(), None);
        assert_eq!(replay.session_revision, revision + 1);
        assert_eq!(observe(&mut replay)["cursor"] != cursor, dt > 0.);
        let sim = replay.sim.as_ref().unwrap();
        assert!(sim.paused);
        assert_eq!(
            sim.control_cursor(1),
            normal.sim.as_ref().unwrap().control_cursor(1)
        );
        let current = &replay.observed.as_ref().unwrap().frame;
        let expected = &normal.observed.as_ref().unwrap().frame;
        assert_eq!(
            (current.frame_id, current.time_ms),
            (expected.frame_id, expected.time_ms)
        );
    }
    assert_eq!(beats, 1);
    assert_eq!(replay.advance_session(0.).unwrap(), "[]");
    assert_eq!(
        inspect(
            &mut replay,
            json!({"op":"pickLiveLayerAt","ndcX":0,"ndcY":0})
        )["reason"],
        "noFrame"
    );
}

#[test]
fn advance_session_rejects_missing_scenes_and_bad_time_before_consuming_a_step() {
    let mut empty = VoxletEngineRuntime::new(64, 1);
    assert_eq!(empty.advance_session(0.).unwrap_err(), "noScene");
    assert_eq!(empty.session_revision, 0);
    let mut rt = loaded();
    let before = observe(&mut rt);
    let revision = rt.session_revision;
    for dt in [-1., f32::NAN, f32::INFINITY] {
        assert!(rt.advance_session(dt).is_err());
        assert_eq!(rt.session_revision, revision);
        assert_eq!(observe(&mut rt), before);
        assert!(rt.observed.is_none());
    }
    // A rejected step cannot swallow the initial ready notification.
    assert_eq!(
        rt.advance_session(0.).unwrap(),
        loaded().step_deterministic(0.).unwrap()
    );
}

#[test]
fn native_live_layer_queries_require_the_submitted_view() {
    let mut rt = loaded();
    rt.step_deterministic(10.).unwrap();
    for op in ["pickLiveLayerAt", "liveLayerHitRegions"] {
        let ask = |x: f32| json!({"op":op,"ndcX":x,"ndcY":0.});
        assert_eq!(inspect(&mut rt, ask(0.))["reason"], "noFrame");
        assert_eq!(inspect(&mut rt, ask(1.5))["reason"], "invalidPoint");
    }
}

#[test]
fn isolated_previews_retain_the_playhead_and_never_authorize_a_pick() {
    let mut rt = loaded();
    rt.resize(640, 360);
    let before = observe(&mut rt);
    let sample = |engine: &mut VoxletEngineRuntime, delta| -> Value {
        serde_json::from_str(&engine.preview_observed_json(delta).unwrap()).unwrap()
    };
    let preview = sample(&mut rt, 125.);
    assert_eq!(preview["frame"]["timeMs"], 125);
    assert_eq!(preview["frame"]["preview"], true);
    assert_eq!(preview["frame"]["headless"], true);
    assert!(preview.get("events").is_none());
    assert_eq!(sample(&mut rt, 125.), preview);
    assert_eq!(observe(&mut rt), before);
    assert!(rt.preview_observed_json(-1.).is_err());
    assert!(rt.preview_observed_json(f32::NAN).is_err());
    let actual: Value = serde_json::from_str(
        &rt.step_observed_json(125., |_, _| panic!("headless compose"))
            .unwrap(),
    )
    .unwrap();
    for field in [
        "actors",
        "timeMs",
        "projection",
        "inverseProjection",
        "frameId",
    ] {
        assert_eq!(preview["frame"][field], actual["frame"][field]);
    }
    let state = observe(&mut rt);
    let previous = rt.observed.as_ref().unwrap().frame.frame_id;
    let _ = sample(&mut rt, 44.);
    assert_eq!(rt.observed.as_ref().unwrap().frame.frame_id, previous);
    assert_eq!(observe(&mut rt), state);
    assert_eq!(
        inspect(&mut rt, json!({"op":"pickLiveLayerAt","ndcX":0,"ndcY":0}))["reason"],
        "noFrame"
    );
}
