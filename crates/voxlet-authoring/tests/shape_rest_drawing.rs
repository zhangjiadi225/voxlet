//! A rest edit changes only the selected live source, including when frame
//! zero used to be held implicitly by existing named clips.
use serde_json::{json, Value};
use voxlet_authoring::{
    playback::Replay,
    portable::{Output, Session},
};
use voxlet_compiler::{
    entity::{Document, Edit, Representation, REST},
    pipelines::sprite::parts::{LiveArt, PngTile},
};

fn source(animated: bool) -> Document {
    let original = PngTile::from_rgba(2, 1, &[6, 12, 7, 127, 20, 40, 60, 255], [2, 2]).unwrap();
    let other = PngTile::from_rgba(1, 1, &[0, 0, 0, 255], [3, 2]).unwrap();
    let mut value = json!({
        "schema_version":5,"entity_id":"panel",
        "parts":{"base":{"role":"base"},"mark":{"role":"mark","parent":"base"},
            "window":{"role":"window","parent":"base"}},
        "representations":{"art":{"kind":"pixels","canvas":[8,6],"live":{
            "tiles":{"old":original,"small":other},
            "layers":[
                {"part":"base","pivot":[1,1],"frames":["old"]},
                {"part":"window","pivot":[2,2],"frames":["small"],"mask_only":true},
                {"part":"mark","pivot":[3,2],"frames":["old","small"],
                    "anchors":{"pin":[3,2]},"mask":"window","sampling":"nearest"}
            ]}}}
    });
    if animated {
        value["actions"] = json!({
            "loop":{"beats_ms":[0,50,100],"looped":true},
            "swap":{"beats_ms":[0,40,100],"angles_deg":{"mark":[0,10,20]}}
        });
        value["representations"]["art"]["live"]["layers"][2]["keys"] =
            json!({"swap":[{},{"frame":1},{"hidden":true}]});
    }
    serde_json::from_value(value).unwrap()
}

fn live(doc: &mut Document) -> &mut LiveArt {
    let Some(Representation::Pixels(art)) = doc.representations.get_mut("art") else {
        panic!("missing pixel art")
    };
    art.live.as_mut().unwrap()
}

fn step(session: &mut Session, command: Value) -> Result<Output, String> {
    session.execute(serde_json::from_value(command).unwrap())
}

fn rest_warp() -> Value {
    json!({"kind":"warp","input":{
        "registered_canvas":[8,6],
        "positions":[[2,2],[4,2],[4,3],[2,3]],"triangles":[[0,1,2],[0,2,3]],
        "handles":[{"vertex":0,"target":[3,2]},{"vertex":1,"target":[5,2]},
                   {"vertex":2,"target":[5,3]},{"vertex":3,"target":[3,3]}],
        "drawing":{"rep":"art","part":"mark","action":REST,"beat":0,
            "expected_tile":"old","tile":"shifted"}
    }})
}

#[test]
fn rest_warp_replays_without_a_clock_and_preserves_named_drawings() {
    for animated in [false, true] {
        let original = source(animated);
        let base = original.revision().unwrap();
        let mut s = Session::default();
        step(
            &mut s,
            json!({"op":"append","sequence":0,"text":serde_json::to_string(&original).unwrap()}),
        )
        .unwrap();
        step(&mut s, json!({"op":"open"})).unwrap();
        let mut bad = rest_warp();
        bad["input"]["drawing"]["beat"] = json!(1);
        assert!(step(
            &mut s,
            json!({"op":"shape_trial","base_revision":base,"tasks":[bad]})
        )
        .is_err());
        let result = step(
            &mut s,
            json!({"op":"shape_trial","base_revision":base,"tasks":[rest_warp()]}),
        )
        .unwrap()
        .result;
        assert_eq!(result["shape_summary"][0]["beats"], json!([0]));
        let candidate = result["candidate_revision"].as_str().unwrap();
        step(
            &mut s,
            json!({"op":"accept","base_revision":base,"candidate_revision":candidate}),
        )
        .unwrap();
        let archive = step(&mut s, json!({"op":"export","revision":candidate})).unwrap();
        let mut next: Document =
            serde_json::from_slice(&archive.files[&format!("sources/{candidate}.json")]).unwrap();
        assert_eq!(next.revision().unwrap(), candidate);
        let art = live(&mut next);
        let tile = art.tiles.remove("shifted").unwrap();
        assert_eq!(tile.origin, [2, 2]);
        // The source PNG includes pixels outside the mask, even at rest.
        assert_eq!(
            tile.rgba([8, 6]).unwrap(),
            (3, 1, vec![0, 0, 0, 0, 6, 12, 7, 127, 20, 40, 60, 255])
        );
        let mark = &mut art.layers[2];
        assert_eq!(mark.frames[0], "old");
        assert_eq!(mark.frames.pop().unwrap(), "shifted");
        assert_eq!(mark.keys.remove(REST).unwrap()[0].frame, 2);
        assert_eq!(
            serde_json::to_value(next).unwrap(),
            serde_json::to_value(original).unwrap()
        );
    }
}

fn replace() -> Edit {
    let drawing = PngTile::from_rgba(1, 1, &[10, 10, 10, 255], [4, 2]).unwrap();
    serde_json::from_value(json!({
        "part":"mark","op":"edit_drawing","action":REST,"beat":0,
        "expected_tile":"old","tile":"next","change":{"kind":"replace","drawing":drawing}
    }))
    .unwrap()
}

#[test]
fn compiled_action_drawings_keep_their_original_pixels_and_visibility() {
    fn samples(doc: &Document, action: &str) -> [Option<Vec<u8>>; 5] {
        let bundle = doc.encode("art").unwrap().decode().unwrap().bundle;
        let actor = &bundle.actors[0].id;
        let mut replay = Replay::new(&bundle);
        replay.play(actor, action).unwrap();
        [0, 39, 40, 75, 100].map(|ms| {
            let pose = replay.at(ms).unwrap();
            let layers = replay.sim.live_layers_at(actor, Some(&pose));
            let selected = layers.iter().find(|layer| layer.part == "mark").unwrap();
            (!selected.hidden).then(|| {
                replay
                    .sim
                    .layer_frame_rgba(actor, "mark", usize::from(selected.frame))
                    .unwrap()
            })
        })
    }
    let before = source(true);
    let after = before.edited("art", &[replace()]).unwrap();
    assert_ne!(samples(&before, REST), samples(&after, REST));
    let old = samples(&before, "swap");
    assert_ne!(old[1], old[2]);
    assert!(old[4].is_none());
    assert_eq!(old, samples(&after, "swap"));
    assert_eq!(samples(&before, "loop"), samples(&after, "loop"));
}

#[test]
fn rest_edits_respect_locks_tile_identity_and_capacity() {
    use voxlet_compiler::entity::Lock;
    for lock in [Lock::Color, Lock::Shape] {
        let mut doc = source(false);
        doc.parts.get_mut("mark").unwrap().locked.insert(lock);
        assert!(doc.edited("art", &[replace()]).is_err());
    }
    let mut doc = source(true);
    let revision = doc.revision().unwrap();
    assert!(doc
        .edited("art", &[replace(), replace()])
        .unwrap_err()
        .contains("expected_tile"));
    assert_eq!(doc.revision().unwrap(), revision);
    live(&mut doc).layers[2]
        .frames
        .resize(u16::MAX as usize, "small".into());
    assert!(doc
        .edited("art", &[replace()])
        .unwrap_err()
        .contains("too many local drawings"));
    live(&mut doc).tiles.insert(
        "next".into(),
        PngTile::from_rgba(1, 1, &[10, 10, 10, 255], [4, 2]).unwrap(),
    );
    live(&mut doc).layers[2].frames[2] = "next".into();
    let mut updated = doc.edited("art", &[replace()]).unwrap();
    assert_eq!(live(&mut updated).layers[2].keys[REST][0].frame, 2);
}

#[test]
fn editing_rest_cannot_make_a_parent_only_pose_override_a_child_joint() {
    use voxlet_compiler::entity::Lock;
    use voxlet_sim::packet::{HostPacket, TimedActorPoseLayer};
    let mut value = serde_json::to_value(source(true)).unwrap();
    value["actions"]["loop"]["angles_deg"] = json!({"base":[0,30,0]});
    // An inactive socket makes the reserved rest clip a valid overlay even
    // before a visible drawing is edited. Its sibling must retain its motion.
    value["parts"]["tag"] = json!({"parent":"base","role":"label"});
    value["sockets"] = json!({"slot":{"parent":"base","options":{"label":"tag"}}});
    value["representations"]["art"]["live"]["layers"]
        .as_array_mut()
        .unwrap()
        .push(json!({"part":"tag","pivot":[2,2],"frames":["small"]}));
    let mut before: Document = serde_json::from_value(value).unwrap();
    before
        .parts
        .get_mut("mark")
        .unwrap()
        .locked
        .insert(Lock::Motion);
    let after = before.edited("art", &[replace()]).unwrap();
    let sample = |doc: &Document, base: &str, overlay: &str| {
        let bundle = doc.encode("art").unwrap().decode().unwrap().bundle;
        let actor = &bundle.actors[0].id;
        let mut replay = Replay::new(&bundle);
        replay.play(actor, base).unwrap();
        replay
            .sim
            .try_apply_packet(HostPacket::SetActorPoseLayers {
                actor_id: actor.clone(),
                layers: vec![TimedActorPoseLayer {
                    root_bone_id: "base".into(),
                    clip_id: overlay.into(),
                    weight: 1.,
                    start_ms: Some(0),
                }],
            })
            .unwrap();
        let frame = replay.at(40).unwrap();
        frame.actor(actor).unwrap().bones.clone()
    };
    for overlay in ["loop", REST] {
        let expected = sample(&before, "swap", overlay);
        assert_ne!(expected, sample(&before, "loop", overlay));
        assert_eq!(sample(&after, "swap", overlay), expected, "{overlay}");
    }
}

#[test]
fn a_held_drawing_alone_cannot_turn_into_a_pose_layer() {
    use voxlet_sim::packet::{ActorPoseLayer, HostPacket};
    let before = source(true);
    let after = before.edited("art", &[replace()]).unwrap();
    let mut bundle = after.encode("art").unwrap().decode().unwrap().bundle;
    let actor_id = bundle.actors[0].id.clone();
    let overlay = |id: &str| HostPacket::SetActorPoseLayer {
        actor_id: actor_id.clone(),
        layer: Some(ActorPoseLayer {
            root_bone_id: "mark".into(),
            clip_id: id.into(),
            weight: 1.,
        }),
    };
    for doc in [&before, &after] {
        let replay = Replay::new(&doc.encode("art").unwrap().decode().unwrap().bundle);
        assert!(replay.sim.validate_packet(&overlay(REST)).is_err());
        assert!(replay.sim.validate_packet(&overlay("swap")).is_ok());
    }

    // Even a single visible held key is still a pose in an ordinary clip.
    let clips = &mut bundle.rigs[0].clips;
    let rest = clips.iter().position(|c| c.id == REST).unwrap();
    let mut named = clips[rest].clone();
    named.id = "intentional".into();
    clips.push(named);
    clips[rest].tracks[0].keyframes[0].translation[0] = 1.;
    let replay = Replay::new(&bundle);
    assert!(replay.sim.validate_packet(&overlay("intentional")).is_ok());
    assert!(replay.sim.validate_packet(&overlay(REST)).is_ok());
}

#[test]
fn static_key_is_single_visible_in_range_and_can_be_reset_to_frame_zero() {
    let mut raw = serde_json::to_value(source(false)).unwrap();
    for keys in [
        json!([]),
        json!([{}, {}]),
        json!([{"hidden":true}]),
        json!([{"frame":2}]),
    ] {
        raw["representations"]["art"]["live"]["layers"][2]["keys"][REST] = keys;
        let doc: Document = serde_json::from_value(raw.clone()).unwrap();
        assert!(doc.encode("art").is_err());
    }
    let mut doc = source(true).edited("art", &[replace()]).unwrap();
    let original = &live(&mut doc).tiles["old"];
    let reset = serde_json::from_value(json!({
        "part":"mark","op":"edit_drawing","action":REST,"beat":0,
        "expected_tile":"next","tile":"old","change":{"kind":"replace","drawing":original}
    }))
    .unwrap();
    let mut restored = doc.edited("art", &[reset]).unwrap();
    assert!(!live(&mut restored).layers[2].keys.contains_key(REST));
    assert_eq!(
        live(&mut restored).layers[2].frames,
        ["old", "small", "next"]
    );
}
