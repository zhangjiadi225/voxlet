use serde_json::json;
use voxlet_compiler::entity::{Document, Selector, SourceMap, REST};
use voxlet_compiler::media::storage::ScratchDir;
use voxlet_format::{VoxletAssetPack, VoxletLimits, VoxletWorldBundle};

fn layered() -> Document {
    serde_json::from_value(json!({
        "schema_version":5,"entity_id":"hinge","license":"CC0-1.0",
        "parts":{
            "base":{"role":"plate","tags":["mount"]},
            "arm":{"role":"bar","parent":"base","side":"right","limits_deg":[-90,90]}
        },
        "actions":{"fold":{"beats_ms":[0,180,490],"angles_deg":{"arm":[0,90,0]}}},
        "representations":{"icon":{"kind":"pixels","canvas":[8,8],"palette":{"b":"#3166ff"},
            "layers":[
                {"part":"base","offset":[2,3],"frames":[["bbb"]]},
                {"part":"arm","offset":[0,0],"pivot":[0.5,0.5],
                 "anchors":{"tip":[2.5,0.5]},"frames":[["bbb"]],
                 "keys":{"fold":[{"shift":[0.5,0.5]},{"shift":[0.5,0.5]},{"hidden":true}]}}
            ]
        }}
    }))
    .unwrap()
}

#[test]
fn regions_survive_same_color_overlap_hiding_and_pivot_rotation() {
    let doc = layered();
    let selector: Selector =
        serde_json::from_value(json!({"under":"base","role":"bar","side":"right"})).unwrap();
    assert_eq!(doc.unique_part(&selector).unwrap(), "arm");
    assert!(doc.unique_part(&Selector::default()).is_err());
    let encoded = doc.encode("icon").unwrap();
    assert_eq!(encoded.report.clip_ids, [REST, "fold"]);
    let limits = VoxletLimits::default();
    let world = VoxletWorldBundle::decode_vxc(&encoded.preview, &limits).unwrap();
    let pack = VoxletAssetPack::decode_vxpack(&encoded.pack, &limits).unwrap();
    assert_eq!(pack.meta.license, "CC0-1.0");
    assert_eq!(pack.cards[0].rgba_frames, world.cards[0].rgba_frames);
    assert_eq!(world.rigs[0].clips[1].duration_ms, 490);
    let map: SourceMap = serde_json::from_slice(&encoded.locations).unwrap();
    let SourceMap::Pixels { frames } = &map else {
        panic!("expected pixels")
    };
    let flat = &frames[1].parts;
    assert_eq!(flat["base"].visible, 0);
    assert!(flat["base"].occluded_by.contains("arm"));
    let turned = &frames[2].parts;
    assert_eq!(turned["arm"].source_pixel(2, 5), Some([2, 0]));
    assert_eq!(turned["base"].visible, 2);
    assert_eq!(frames[3].parts["arm"].visible, 0);
    assert_eq!(frames[3].parts["base"].visible, 3);
    assert_eq!(
        world.cards[0].rgba_frames[2][(5 * 8 + 2) * 4..(5 * 8 + 3) * 4],
        [49, 102, 255, 255]
    );
}

#[test]
fn portable_artifacts_reject_changed_files_and_invalid_sources() {
    let mut doc = layered();
    let tmp = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let result = doc.build(tmp.path(), None).unwrap();
    let rep = &result.representations["icon"];
    rep.verify(tmp.path()).unwrap();
    std::fs::write(tmp.path().join(&rep.vxc_path), b"unrelated").unwrap();
    assert!(rep.verify(tmp.path()).is_err());
    doc.actions.get_mut("fold").unwrap().beats_ms.swap(1, 2);
    assert!(doc.compile("icon").is_err());
    doc.parts.get_mut("base").unwrap().parent = Some("arm".into());
    assert!(doc.part_order().is_err());
}

#[test]
fn paint_only_one_rotated_frame_and_reject_occlusion_and_locks() {
    use voxlet_compiler::entity::{Edit, Lock, Representation};
    let mut doc = layered();
    let Representation::Pixels(art) = doc.representations.get_mut("icon").unwrap() else {
        panic!()
    };
    art.palette.insert("w".into(), "#ffffff".into());
    let op = |part: &str, beat: usize, canvas: [u16; 2]| -> Edit {
        serde_json::from_value(json!({
            "op":"paint_pixel","part":part,"action":"fold","beat":beat,"canvas":canvas,"glyph":"w"
        }))
        .unwrap()
    };
    let before = doc
        .compile("icon")
        .unwrap()
        .bundle
        .cards
        .remove(0)
        .rgba_frames;
    let paint = op("arm", 1, [2, 5]);
    let edited = doc.edited("icon", std::slice::from_ref(&paint)).unwrap();
    let after = edited
        .compile("icon")
        .unwrap()
        .bundle
        .cards
        .remove(0)
        .rgba_frames;
    let changes: Vec<_> = before
        .iter()
        .zip(&after)
        .enumerate()
        .flat_map(|(i, (a, b))| {
            a.chunks(4)
                .zip(b.chunks(4))
                .enumerate()
                .filter(|(_, (x, y))| x != y)
                .map(move |(j, _)| (i, j))
        })
        .collect();
    assert_eq!(changes, [(2, 5 * 8 + 2)]);
    assert!(doc.edited("icon", &[op("base", 0, [2, 3])]).is_err());
    assert!(doc.edited("icon", &[op("arm", 2, [2, 3])]).is_err());
    doc.parts.get_mut("arm").unwrap().locked.insert(Lock::Shape);
    let erase=serde_json::from_value(json!({"op":"paint_pixel","part":"arm","action":"fold","beat":1,"canvas":[2,5],"glyph":"."})).unwrap();
    assert!(doc.edited("icon", &[erase]).is_err());
    assert!(doc.edited("icon", std::slice::from_ref(&paint)).is_ok());
    doc.parts.get_mut("arm").unwrap().locked.insert(Lock::Color);
    assert!(doc.edited("icon", &[paint]).is_err());
}

#[test]
fn static_paint_uses_palette_width_and_preserves_existing_held_frames() {
    let doc: Document = serde_json::from_value(json!({
        "schema_version":5,"entity_id":"dial","parts":{"dial":{"role":"gauge"}},
        "actions":{"hold":{"beats_ms":[0,300]}},
        "representations":{"p":{"kind":"pixels","canvas":[4,4],
            "palette":{"01":"#112233","02":"#aabbccfe"},
            "layers":[{"part":"dial","offset":[1,1],"frames":[["0101","..02"]]}]}}
    }))
    .unwrap();
    let op = |glyph: &str| {
        serde_json::from_value(json!({"op":"paint_pixel","part":"dial",
        "action":REST,"beat":0,"canvas":[2,1],"glyph":glyph}))
        .unwrap()
    };
    assert!(doc.edited("p", &[op(".")]).is_err());
    let edited = doc.edited("p", &[op("02")]).unwrap();
    let card = edited
        .encode("p")
        .unwrap()
        .decode()
        .unwrap()
        .bundle
        .cards
        .remove(0);
    for (frame, rgba) in [[170, 187, 204, 254], [17, 34, 51, 255], [17, 34, 51, 255]]
        .iter()
        .enumerate()
    {
        let pixels = card.decode_true_color_frame_rgba(frame).unwrap();
        assert_eq!(&pixels[24..28], rgba);
        assert_eq!(&pixels[36..40], &[0, 0, 0, 0]);
    }
    let new_action=serde_json::from_value(json!({"op":"animate","part":"dial","action":"turn","beats_ms":[0,120],"angles_deg":[0,10]})).unwrap();
    let animated = edited.edited("p", &[new_action]).unwrap();
    let card = animated.compile("p").unwrap().bundle.cards.remove(0);
    assert_eq!(card.rgba_frames[3], card.rgba_frames[0]);
    assert_ne!(card.rgba_frames[1], card.rgba_frames[0]);
    let mut still = doc;
    still.actions.clear();
    let recolor = |glyph: &str| {
        serde_json::from_value(json!({"op":"paint_pixel","part":"dial",
        "action":REST,"beat":0,"canvas":[2,1],"glyph":glyph,"color":"#2030ee"}))
        .unwrap()
    };
    assert!(still.edited("p", &[recolor("01")]).is_err());
    let changed = still.edited("p", &[recolor("03")]).unwrap();
    let card = changed.compile("p").unwrap().bundle.cards.remove(0);
    assert_eq!(&card.rgba_frames[0][24..28], &[32, 48, 238, 255]);
    let edited = still.edited("p", &[op("..")]).unwrap();
    let rep = edited.encode("p").unwrap();
    assert_eq!(rep.report.clip_ids, [REST]);
    let pixels = rep.decode().unwrap().bundle.cards[0]
        .decode_true_color_frame_rgba(0)
        .unwrap();
    assert_eq!(&pixels[24..28], &[0; 4]);
}

#[test]
fn recolor_preserves_same_color_pixels_behind_another_layer_and_other_beats() {
    let doc:Document=serde_json::from_value(json!({
        "schema_version":5,"entity_id":"lights","parts":{"panel":{"role":"panel"},"cap":{"role":"cover"}},
        "actions":{"on":{"beats_ms":[0,400]}},
        "representations":{"front":{"kind":"pixels","canvas":[4,4],"palette":{"x":"#123456"},"layers":[
            {"part":"panel","offset":[0,1],"frames":[["xxxx"]]},
            {"part":"cap","offset":[1,1],"frames":[["xx"]]}
        ]}}
    })).unwrap();
    let edit=serde_json::from_value(json!({"op":"recolor_visible","action":"on","beat":0,"part":"panel","from":"x","glyph":"y","color":"#ffb034"})).unwrap();
    let painted = doc.edited("front", &[edit]).unwrap();
    let voxlet_compiler::entity::Representation::Pixels(art) = &painted.representations["front"]
    else {
        panic!()
    };
    let layer = &art.layers[0];
    let frames = &layer.keys["on"];
    assert_eq!(layer.frames[frames[0].frame], ["yxxy"]);
    assert_eq!(layer.frames[frames[1].frame], ["xxxx"]);
    assert_eq!(art.layers[1].frames[0], ["xx"]);
}

#[test]
fn batch_recolor_follows_new_ownership_and_shared_loop_keys() {
    let doc: Document = serde_json::from_value(json!({
        "schema_version":5, "entity_id":"lights","parts":{"panel":{"role":"panel"}},
        "actions":{"on":{"looped":true,"beats_ms":[0,200,400]}},
        "representations":{"front":{"kind":"pixels","canvas":[4,4],
            "palette":{"x":"#123456","y":"#ffca24","z":"#998877"},
            "layers":[{"part":"panel","offset":[0,1],"frames":[["xxxx"]]}]}}
    }))
    .unwrap();
    let edit = |beat, from: &str, glyph: &str| {
        serde_json::from_value(json!({
        "op":"recolor_visible","action":"on","part":"panel","beat":beat,"from":from,"glyph":glyph
    })).unwrap()
    };
    let operations = [edit(0, "x", "y"), edit(1, "x", "y")];
    let batch = doc.edited("front", &operations).unwrap();
    let ordered = doc
        .edited("front", &operations[..1])
        .unwrap()
        .edited("front", &operations[1..])
        .unwrap();
    assert_eq!(batch.revision().unwrap(), ordered.revision().unwrap());
    // Terminal and origin refer to the same drawing in a loop.
    let seam = doc
        .edited("front", &[edit(0, "x", "y"), edit(2, "y", "z")])
        .unwrap();
    let repeated = doc
        .edited("front", &[edit(0, "x", "y"), edit(0, "y", "z")])
        .unwrap();
    assert_eq!(seam.revision().unwrap(), repeated.revision().unwrap());
    assert!(doc
        .edited("front", &[edit(0, "x", "y"), edit(2, "x", "z")])
        .is_err());
}

#[test]
fn sparse_drawings_keep_distinct_beat_maps_and_shared_pixel_ownership() {
    for (layers, beats) in [(13, 19), (20, 12)] {
        check_sparse_drawings(layers, beats);
    }
}

fn check_sparse_drawings(layers: usize, beats: usize) {
    let mut source = json!({
        "schema_version":5,"entity_id":"sparse","parts":{},
        "actions":{"move":{"beats_ms":(0..beats).map(|i|i*100).collect::<Vec<_>>(),"angles_deg":{}}},
        "representations":{"view":{"kind":"pixels","canvas":[256,256],"palette":{"x":"#ff8000","y":"#0080ff80"},"layers":[]}}
    });
    for i in 0..layers {
        let part = format!("p{i}");
        source["parts"][&part] = json!({"role":"panel"});
        let mut layer = json!({"part":part,"offset":[8+12*i,10],"frames":[["xx","xx"]]});
        if i + 1 == layers {
            layer["offset"] = json!([8, 10]);
            layer["frames"] = json!([["y.", "yy"]]);
            layer["keys"] =
                json!({"move":(0..beats).map(|b|json!({"shift":[b%2,0]})).collect::<Vec<_>>()});
        }
        source["representations"]["view"]["layers"]
            .as_array_mut()
            .unwrap()
            .push(layer);
    }
    let doc: Document = serde_json::from_value(source.clone()).unwrap();
    let product = doc.encode("view").unwrap().decode().unwrap();
    let SourceMap::Pixels { frames } = product.locations else {
        panic!()
    };
    assert_eq!(frames.len(), beats + 1);
    let top = format!("p{}", layers - 1);
    for i in 1..=beats {
        let frame = &frames[i];
        assert_eq!(frame.beat, i - 1);
        assert_eq!(frame.time_ms, (i - 1) as u32 * 100);
        assert_eq!(frame.parts.len(), layers);
        for layer in 0..layers - 1 {
            assert_eq!(frame.parts[&format!("p{layer}")].visible, 4);
        }
        assert_eq!(frame.parts[&top].visible, 3);
        assert_eq!(frame.parts[&top].contains(8, 10), i % 2 == 1);
        assert_eq!(frame.image_id, frames[1 + (i - 1) % 2].image_id);
    }
    assert_ne!(frames[1].image_id, frames[2].image_id);
    source["representations"]["view"]["canvas"] = json!([65535, 65535]);
    assert!(serde_json::from_value::<Document>(source)
        .unwrap()
        .compile("view")
        .unwrap_err()
        .contains("budget"));
}

#[test]
fn off_beat_angle_does_not_invalidate_held_art_or_legacy_serialization() {
    use voxlet_compiler::entity::Edit;
    let doc = layered();
    let rev = doc.revision().unwrap();
    let raw = serde_json::to_vec(&doc).unwrap();
    assert_eq!(
        serde_json::to_string(&doc.actions["fold"]).unwrap(),
        r#"{"beats_ms":[0,180,490],"angles_deg":{"arm":[0.0,90.0,0.0]},"looped":false}"#
    );
    assert_eq!(
        Document::decode_source(&raw, Some(&rev), |_| panic!())
            .unwrap()
            .revision()
            .unwrap(),
        rev
    );
    let edit: Edit = serde_json::from_value(json!({
        "op":"insert_key","part":"arm","action":"fold","key":{"ms":99,"deg":-30}
    }))
    .unwrap();
    let next = doc.edited("icon", &[edit]).unwrap();
    let before = doc.encode("icon").unwrap();
    let after = next.encode("icon").unwrap();
    assert!(
        before.preview == after.preview
            && before.pack == after.pack
            && before.locations == after.locations
    );
    // Removing the original 180ms key changes the drawing at that beat by interpolation.
    let remove: Edit = serde_json::from_value(json!({
        "op":"remove_key","part":"arm","action":"fold","ms":180
    }))
    .unwrap();
    let changed = next.edited("icon", &[remove]).unwrap();
    let updated = changed.encode("icon").unwrap();
    assert!(updated.locations != after.locations);
    assert_eq!(updated.report.frames, after.report.frames);
}
