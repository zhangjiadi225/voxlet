use serde_json::json;
use voxlet_compiler::entity::{Document, Selector, SourceMap, REST};
use voxlet_compiler::media::storage::ScratchDir;
use voxlet_format::{VoxletAssetPack, VoxletLimits, VoxletWorldBundle};

fn layered() -> Document {
    serde_json::from_value(json!({
        "schema_version":2,"entity_id":"hinge","license":"CC0-1.0",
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
