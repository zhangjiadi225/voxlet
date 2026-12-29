use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};
use std::fs;
use voxlet_compiler::{
    entity::{Compilation, Document, Edit, SourceMap},
    media::storage::ScratchDir,
    recipe::Assets,
};
use voxlet_format::{
    LayerSampling, VoxletAssetPack, VoxletLimits, VoxletWorldBundle, CAP_LIVE_LAYERS,
};

fn png(tone: u8) -> String {
    let mut rgba = [0; 4 * 4 * 4];
    rgba[20..28].copy_from_slice(&[tone, 25, 30, 1, 88, 100, 7, 255]);
    let mut bytes = vec![];
    {
        let mut encoder = png::Encoder::new(&mut bytes, 4, 4);
        encoder.set_color(png::ColorType::Rgba);
        encoder
            .write_header()
            .unwrap()
            .write_image_data(&rgba)
            .unwrap();
    }
    STANDARD.encode(bytes)
}

fn source() -> Value {
    json!({
        "schema_version":5,"entity_id":"hinge","license":"CC0-1.0",
        "parts":{"head":{"role":"head"},"eye":{"role":"eye","parent":"head"}},
        "actions":{"nod":{
            "beats_ms":[0,100,200,400],
            "tracks":{"head":{"kind":"angle","keys":[{"ms":0,"deg":0},{"ms":50,"deg":30},{"ms":400,"deg":0}]}},
            "representation_tracks":{"front":{"eye":{"kind":"trs","keys":[
                {"ms":0,"translation":[0,0,0],"rotation_quat":[0,0,0,1],"scale":[1,1,1]},
                {"ms":400,"translation":[8,4,0],"rotation_quat":[0,0,0,1],"scale":[2,1,1]}
            ]}}}
        }},
        "representations":{"front":{"kind":"pixels","canvas":[16,16],"world_height":8,
            "live":{"tiles":{
                "base":{"png":png(1)},"open":{"png":png(1),"origin":[3,5]},"closed":{"png":png(2),"origin":[4,6]}
            },"layers":[
                {"part":"head","pivot":[8,8],"frames":["base"]},
                {"part":"eye","pivot":[5,6],"anchors":{"look":[6,7]},"sampling":"nearest","frames":["open","closed"],
                    "keys":{"nod":[{},{"frame":1},{"hidden":true},{}]}}
            ]}
        }}
    })
}

fn document(value: Value) -> Document {
    serde_json::from_value(value).unwrap()
}

#[test]
fn standalone_pack_keeps_original_coordinates_drawing_names_and_continuous_keys() {
    let doc = document(source());
    let limits = VoxletLimits::default();
    let encoded = doc.encode("front").unwrap();
    assert_eq!(encoded.report.resolution, "16x16");
    let empty = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let file = empty.path().join("standalone.vxpack");
    fs::write(&file, &encoded.pack).unwrap();
    let pack = VoxletAssetPack::decode_vxpack(&fs::read(file).unwrap(), &limits).unwrap();
    assert_eq!(pack.required_capabilities(), CAP_LIVE_LAYERS);
    assert_eq!(pack.meta.version, doc.dependency("front").unwrap());
    assert_eq!(pack.meta.license, "CC0-1.0");
    let world = VoxletWorldBundle::decode_vxc(&encoded.preview, &limits).unwrap();
    assert_eq!(world.camera_presets[0].target, [0., 0., 4.]);
    assert_eq!(world.camera_presets[0].ortho_height_voxels, 8.);
    assert!(world.scroll_tour.is_empty());
    let rig = &world.rigs[0];
    let live = rig
        .extensions
        .as_ref()
        .unwrap()
        .live_layers
        .as_ref()
        .unwrap();
    assert_eq!(
        Some(live),
        pack.rigs[0]
            .extensions
            .as_ref()
            .unwrap()
            .live_layers
            .as_ref()
    );
    assert_eq!(pack.cards.len(), 2);
    let SourceMap::LiveLayers { tiles, .. } = serde_json::from_slice(&encoded.locations).unwrap()
    else {
        panic!("missing live drawing locations")
    };
    assert_eq!(tiles["open"].card_id, tiles["base"].card_id);
    assert_eq!(tiles["open"].origin, [4, 6]);
    let card = pack
        .cards
        .iter()
        .find(|c| c.id == tiles["base"].card_id)
        .unwrap();
    assert_eq!([card.width, card.height], [2, 1]);
    assert_eq!(card.rgba_frames[0], [1, 25, 30, 1, 88, 100, 7, 255]);
    assert_eq!(live.layers[0].sampling, LayerSampling::Linear);
    assert_eq!(live.layers[1].sampling, LayerSampling::Nearest);
    assert_eq!(live.layers[1].anchors["look"], [6., 7.]);
    assert_eq!(live.layers[1].pivot, [5., 6.]);
    assert_eq!(live.layers[1].frames[1], tiles["closed"]);
    assert_eq!(rig.bones[0].rest_offset, [8., 8., 0.]);
    assert_eq!(rig.bones[1].rest_offset, [-3., -2., 0.]);
    let eye = &rig.clips[1]
        .tracks
        .iter()
        .find(|t| t.bone_id == "eye")
        .unwrap()
        .keyframes;
    assert_eq!(
        eye.iter().map(|k| k.frame_index).collect::<Vec<_>>(),
        [0, 1, u16::MAX, 0]
    );
    assert_eq!(eye[1].translation, [2., 1., 0.]);
    assert_eq!(eye[1].scale, [1.25, 1., 1.]);
    let (merged, _) = Assets::from(pack).merge(world, "copy.", &limits).unwrap();
    let tile = &merged.rigs[1]
        .extensions
        .as_ref()
        .unwrap()
        .live_layers
        .as_ref()
        .unwrap()
        .layers[1]
        .frames[0];
    assert_eq!(tile.card_id, format!("copy.{}", tiles["open"].card_id));
    merged.encode_vxc().unwrap();
}

#[test]
fn parent_order_and_painter_order_are_independent_and_static_duration_adds_no_tiles() {
    let mut raw = source();
    let parts = &mut raw["parts"];
    parts["clip"] = json!({"role":"clip","parent":"eye"});
    parts["upper"] = json!({"role":"arm"});
    parts["forearm"] = json!({"role":"arm","parent":"upper"});
    parts["hand"] = json!({"role":"hand","parent":"forearm"});
    let layers = raw["representations"]["front"]["live"]["layers"]
        .as_array_mut()
        .unwrap();
    for (part, pivot) in [
        ("clip", [4, 2]),
        ("upper", [8, 7]),
        ("forearm", [10, 10]),
        ("hand", [12, 11]),
    ] {
        layers.insert(0, json!({"part":part,"pivot":pivot,"frames":["base"]}));
    }
    let first = document(raw.clone()).compile("front").unwrap().bundle;
    raw["actions"]["still"] = json!({"beats_ms":[0,30000,60000,120000]});
    let world = document(raw).compile("front").unwrap().bundle;
    assert_eq!(first.cards.len(), world.cards.len());
    assert_eq!(world.cards.len(), 2);
    let rig = &world.rigs[0];
    let layers = &rig
        .extensions
        .as_ref()
        .unwrap()
        .live_layers
        .as_ref()
        .unwrap()
        .layers;
    assert_eq!(rig.bones[layers[0].bone_index as usize].id, "hand");
    for l in layers {
        let mut index = l.bone_index;
        let mut xy = [0., 0.];
        loop {
            let bone = &rig.bones[index as usize];
            xy[0] += bone.rest_offset[0];
            xy[1] += bone.rest_offset[1];
            let Some(parent) = bone.parent_index else {
                break;
            };
            assert!(parent < index);
            index = parent;
        }
        assert_eq!(xy, l.pivot);
    }
}

#[test]
fn reopened_and_incremental_outputs_match_cold_build_after_each_change() {
    let raw = source();
    let doc = document(raw.clone());
    let built = Compilation::new(&doc).unwrap();
    let tmp = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let index = built.materialize(&doc, tmp.path()).unwrap();
    let stored = Document::read_source(tmp.path(), built.revision()).unwrap();
    let reopened = Compilation::reopen(&stored, tmp.path(), &index).unwrap();
    assert_eq!(reopened.work().reused_representations, ["front"]);
    let edit: Edit = serde_json::from_value(
        json!({"op":"update_key","action":"nod","part":"head","key":{"ms":50,"deg":40}}),
    )
    .unwrap();
    let (next, changed) = reopened.edited(&stored, [("front", &[edit][..])]).unwrap();
    assert_eq!(changed.work().rebuilt_representations, ["front"]);
    assert_eq!(
        changed.archive(&next).unwrap().files,
        next.archive(None).unwrap().files
    );
    assert_ne!(
        next.dependency("front").unwrap(),
        doc.dependency("front").unwrap()
    );
    for field in ["png", "order", "offbeat"] {
        let mut changed = raw.clone();
        let live = &mut changed["representations"]["front"]["live"];
        match field {
            "png" => live["tiles"]["open"]["png"] = json!(png(19)),
            "order" => live["layers"].as_array_mut().unwrap().reverse(),
            _ => changed["actions"]["nod"]["tracks"]["head"]["keys"][1]["deg"] = json!(55),
        }
        let next = document(changed);
        let fresh = next.archive(None).unwrap();
        let result = next.materialize(tmp.path(), None, Some(&index)).unwrap();
        let rep = &result.representations["front"];
        assert_ne!(rep.vxc_path, index.representations["front"].vxc_path);
        let asset = rep.asset.as_ref().unwrap();
        for path in [&rep.vxc_path, &asset.pack_path, &asset.locations_path] {
            assert_eq!(
                fs::read(tmp.path().join(path)).unwrap(),
                fresh.files[path],
                "{field} {path}"
            );
        }
    }
}

#[test]
fn converting_a_shared_hinge_to_local_trs_preserves_canvas_motion() {
    use voxlet_compiler::entity::JointTrack;
    let mut raw = source();
    raw["representations"]["second"] = raw["representations"]["front"].clone();
    let doc = document(raw);
    let built = Compilation::new(&doc).unwrap();
    let change: Edit = serde_json::from_value(json!({
        "op":"insert_key","action":"nod","part":"head","local":true,
        "key":{"ms":135,"translation":[2,1,0],"rotation_quat":[0,0,0,1],"scale":[1.1,1.1,1]}
    }))
    .unwrap();
    let (edited, rebuilt) = built.edited(&doc, [("front", &[change][..])]).unwrap();
    let tracks = &edited.actions["nod"].representation_tracks;
    let JointTrack::Trs { keys } = &tracks["front"]["head"] else {
        panic!("expected converted transform track");
    };
    assert_eq!(keys[1].ms, 50);
    assert_eq!(
        keys[1].rotation_quat,
        glam::Quat::from_rotation_z(30_f32.to_radians()).to_array()
    );
    assert_eq!(keys[2].translation, [2., 1., 0.]);
    assert!(matches!(tracks["second"]["head"], JointTrack::Angle { .. }));
    assert_eq!(rebuilt.work().reused_representations, ["second"]);
    assert_eq!(
        rebuilt.archive(&edited).unwrap().files,
        edited.archive(None).unwrap().files
    );
}

#[test]
fn palette_edits_on_live_drawings_return_an_error() {
    let doc = document(source());
    for change in [
        json!({"op":"paint_pixel","part":"head","action":"nod","beat":0,"canvas":[1,1],"glyph":"."}),
        json!({"op":"recolor_visible","part":"head","action":"nod","beat":0,"from":"a","glyph":"b","color":"#00ff00"}),
    ] {
        let edit: Edit = serde_json::from_value(change).unwrap();
        let error = doc.edited("front", &[edit]).unwrap_err();
        assert!(error.contains("baked pixel layer"), "{error}");
    }
}

#[test]
fn reject_ambiguous_or_unsafe_layer_sources() {
    let raw = source();
    let mut wildcard = raw.clone();
    wildcard["parts"]["*"] = wildcard["parts"]
        .as_object_mut()
        .unwrap()
        .remove("eye")
        .unwrap();
    wildcard["representations"]["front"]["live"]["layers"][1]["part"] = json!("*");
    wildcard["actions"]["nod"]
        .as_object_mut()
        .unwrap()
        .remove("representation_tracks");
    assert!(document(wildcard)
        .validate()
        .unwrap_err()
        .contains("reserved"));
    let mut obsolete = raw.clone();
    obsolete["schema_version"] = json!(4);
    assert!(serde_json::from_value::<Document>(obsolete)
        .unwrap_err()
        .to_string()
        .contains("unsupported entity schema_version 4"));
    for (pointer, bad) in [
        ("/parts/head/parent", json!("eye")),
        ("/representations/front/canvas", json!([65535, 65535])),
        ("/representations/front/live/layers/1/part", json!("head")),
        ("/representations/front/live/layers/1/pivot", json!([1, 17])),
        (
            "/representations/front/live/layers/1/frames/0",
            json!("missing"),
        ),
        (
            "/representations/front/live/layers/1/keys/nod/0/frame",
            json!(2),
        ),
        (
            "/representations/front/live/tiles/base/png",
            json!("bad data"),
        ),
        (
            "/representations/front/live/tiles/base/origin",
            json!([15, 0]),
        ),
        ("/representations/front/palette", json!({"a":"#ffffff"})),
        (
            "/actions/nod/representation_tracks/front/eye/keys/0/translation",
            json!([0, 0, 1]),
        ),
    ] {
        let mut value = raw.clone();
        let (root, key) = pointer.rsplit_once('/').unwrap();
        if let Some(slot) = value.pointer_mut(pointer) {
            *slot = bad;
        } else {
            value.pointer_mut(root).unwrap()[key] = bad;
        }
        assert!(document(value).compile("front").is_err(), "{pointer}");
    }
    for (key, entry) in [
        ("parts", r#""head":{"role":"head"}"#),
        ("tiles", r#""open":{"png":"ignored"}"#),
    ] {
        let duplicate = raw.to_string().replacen(
            &format!(r#""{key}":{{"#),
            &format!(r#""{key}":{{{entry},"#),
            1,
        );
        assert!(serde_json::from_str::<Document>(&duplicate)
            .unwrap_err()
            .to_string()
            .contains("duplicate identifier"));
    }
}

#[test]
fn masks_bind_by_part_even_when_the_consumer_is_painted_first() {
    let mut raw = source();
    let layers = raw["representations"]["front"]["live"]["layers"]
        .as_array_mut()
        .unwrap();
    layers[0]["mask_only"] = json!(true);
    layers[1]["mask"] = json!("head");
    layers.reverse();
    let doc = document(raw);
    let encoded = doc.encode("front").unwrap();
    let world = VoxletWorldBundle::decode_vxc(&encoded.preview, &VoxletLimits::default()).unwrap();
    let rig = &world.rigs[0];
    let layers = &rig
        .extensions
        .as_ref()
        .unwrap()
        .live_layers
        .as_ref()
        .unwrap()
        .layers;
    assert_eq!(layers[0].mask_bone, Some(layers[1].bone_index));
    assert!(layers[1].mask_only);
    assert_eq!(
        world.required_v6_capabilities(),
        CAP_LIVE_LAYERS | voxlet_format::CAP_LAYER_MASKS
    );
    assert_ne!(
        doc.dependency("front").unwrap(),
        document(source()).dependency("front").unwrap()
    );

    for (target, source, only) in [
        ("eye", "", false),
        ("head", "eye", false),
        ("missing", "", false),
        ("", "", true),
    ] {
        let mut raw = self::source();
        let layers = &mut raw["representations"]["front"]["live"]["layers"];
        if !target.is_empty() {
            layers[1]["mask"] = json!(target);
        }
        if !source.is_empty() {
            layers[0]["mask"] = json!(source);
        }
        layers[0]["mask_only"] = json!(only);
        let error = document(raw).validate().unwrap_err();
        assert!(error.contains("mask"), "{error}");
    }
}

#[test]
fn asset_pack_validation_checks_mask_sources_and_their_drawings_before_encoding() {
    use voxlet_compiler::validate_asset_pack;
    let limits = VoxletLimits::default();
    let mut raw = source();
    let layers = &mut raw["representations"]["front"]["live"]["layers"];
    layers[0]["mask_only"] = json!(true);
    layers[1]["mask"] = json!("head");
    let encoded = document(raw).encode("front").unwrap();
    let pack = VoxletAssetPack::decode_vxpack(&encoded.pack, &limits).unwrap();
    assert!(validate_asset_pack(&pack, &limits).is_valid());
    let tight = VoxletLimits {
        max_instances_per_frame: 1,
        ..Default::default()
    };
    assert!(!validate_asset_pack(&pack, &tight).is_valid());

    let reject = |edit: fn(&mut [voxlet_format::LiveLayer]), reason: &str| {
        let mut invalid = pack.clone();
        let ext = invalid.rigs[0].extensions.as_mut().unwrap();
        edit(&mut ext.live_layers.as_mut().unwrap().layers);
        assert!(invalid.encode_vxpack().is_err());
        let report = validate_asset_pack(&invalid, &limits);
        assert!(
            report.errors.iter().any(|e| e.contains(reason)),
            "{report:?}"
        );
    };
    reject(
        |layers| layers[1].mask_bone = Some(layers[1].bone_index),
        "mask",
    );
    reject(|layers| layers[1].mask_bone = Some(42), "mask");
    reject(|layers| layers[1].mask_bone = None, "mask");
    reject(
        |layers| layers[0].frames[0].card_id = "missing".into(),
        "missing layer card",
    );
}
