use serde_json::json;
use voxlet_compiler::entity::{Document, SourceMap, REST};
use voxlet_compiler::pipelines::surface::Shape;
use voxlet_format::{BoneVisual, VoxletAssetPack, VoxletLimits, VoxletWorldBundle};

fn spindle() -> Document {
    serde_json::from_value(json!({
        "schema_version":2, "entity_id":"spindle",
        "parts":{"rim":{"role":"wheel"},"axle":{"parent":"rim","role":"shaft"}},
        "actions":{"turn":{"beats_ms":[0,200,600],"angles_deg":{"axle":[0,90,0]}}},
        "representations":{"solid":{"kind":"surface","spacing":0.4,
            "nodes":{"rim":{"patches":{"ring":{"material":{"rgb":[10,20,30]},
                "shape":{"kind":"revolve","profile":[[6,0],[15,0],[15,4],[6,4],[6,0]]}}}},
            "axle":{"offset":[0.8,0,2],"axis":[0,0,1],"anchors":{"end":[0,0,4]},"patches":{
                "cylinder":{"material":{"rgb":[200,150,100]},"shape":{"kind":"cylinder","radius":5,"height":8}},
                "mark":{"center":[0,0,4.1],"material":{"rgb":[255,255,255]},"shape":{"kind":"points","points":{
                    "dot":{"pos":[2,0,0],"normal":[0,0,1],"radius":0.3}
                }}}
            }}}}}
    })).unwrap()
}

#[test]
fn particle_only_geometry_retains_source_addresses_through_lod_order_and_v5() {
    let doc = spindle();
    let encoded = doc.encode("solid").unwrap();
    assert_eq!(encoded.preview, doc.encode("solid").unwrap().preview);
    let limits = VoxletLimits::default();
    let world = VoxletWorldBundle::decode_vxc(&encoded.preview, &limits).unwrap();
    let pack = VoxletAssetPack::decode_vxpack(&encoded.pack, &limits).unwrap();
    assert!(
        world.bricks.is_empty()
            && world.cards.is_empty()
            && world.placed_cards.is_empty()
            && world.chunks.is_empty()
    );
    assert_eq!(world.surfels, pack.surfels);
    assert!(pack.cards.is_empty() && pack.bricks.is_empty());
    assert_eq!(world.surfel_bindings.len(), 2);
    let rig = &world.rigs[0];
    assert!(rig
        .bones
        .iter()
        .all(|b| matches!(b.visual, BoneVisual::Empty)));
    assert_eq!(rig.bones[1].parent_index, Some(0));
    assert_eq!(rig.clips[1].tracks[0].bone_id, "axle");
    assert_eq!(encoded.report.clip_ids, [REST, "turn"]);
    let SourceMap::Surface { parts } = serde_json::from_slice(&encoded.locations).unwrap() else {
        panic!()
    };
    let rim = &world.surfels[0];
    assert!(rim.lod_levels.len() > 1);
    assert_eq!(parts["rim"].points.len(), rim.points.len());
    for (&word, a) in rim.points.iter().zip(&parts["rim"].points) {
        let p = rim.unpack_point(word);
        let [x, y, z] = p.pos;
        let r = x.hypot(y);
        let radial = (x * p.normal[0] + y * p.normal[1]) / r;
        assert!((5.999..=15.001).contains(&r) && (-0.001..=4.001).contains(&z));
        assert_eq!(p.rgb, [10, 20, 30]);
        match a.section {
            0 => assert!(z.abs() < 0.001 && p.normal[2] < -0.99),
            1 => assert!((r - 15.).abs() < 0.001 && radial > 0.99),
            2 => assert!((z - 4.).abs() < 0.001 && p.normal[2] > 0.99),
            3 => assert!((r - 6.).abs() < 0.001 && radial < -0.99),
            _ => panic!(),
        }
    }
    assert_eq!(parts["axle"].rest_origin, [0.8, 0., 2.]);
    assert_eq!(
        world.surfel_bindings[1].root_bone_id.as_deref(),
        Some("axle")
    );
    assert!(!world.surfels[1].is_skinned());
}

#[test]
fn reject_degenerate_sources_and_excessive_allocations_before_sampling() {
    let mut doc = spindle();
    let voxlet_compiler::entity::Representation::Surface(m) =
        doc.representations.get_mut("solid").unwrap()
    else {
        panic!()
    };
    m.spacing = f32::MIN_POSITIVE;
    assert!(doc.compile("solid").unwrap_err().contains("budget"));
    let voxlet_compiler::entity::Representation::Surface(m) =
        doc.representations.get_mut("solid").unwrap()
    else {
        panic!()
    };
    m.spacing = 1.;
    m.nodes
        .get_mut("rim")
        .unwrap()
        .patches
        .get_mut("ring")
        .unwrap()
        .shape = Shape::Plane { size: [2., 0.] };
    assert!(doc.compile("solid").is_err());
}
