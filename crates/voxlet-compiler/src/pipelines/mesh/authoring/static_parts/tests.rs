use super::*;
use crate::entity::Representation;
use crate::pipelines::mesh::tests::{pack_glb, two_bone_source};
use crate::pipelines::mesh::{
    load_animated_glb_bytes, EditableImportClassification as Class,
    EditableRejectionReason as Reason,
};
use crate::pipelines::surface::Shape;
use glam::{Vec2, Vec3};
use serde_json::json;

fn part(name: &str, nodes: &[usize]) -> StaticPart {
    StaticPart {
        part: name.into(),
        nodes: nodes.to_vec(),
    }
}

fn instances() -> (Value, Vec<u8>) {
    let (mut doc, mut bin) = two_bone_source();
    let offset = bin.len();
    for v in [0.0f32, 0., 0.5, 0.8, 1., 1.] {
        bin.extend(v.to_le_bytes());
    }
    doc["bufferViews"]
        .as_array_mut()
        .unwrap()
        .push(json!({"buffer":0,"byteOffset":offset,"byteLength":24}));
    doc["accessors"]
        .as_array_mut()
        .unwrap()
        .push(json!({"bufferView":6,"componentType":5126,"count":3,"type":"VEC2"}));
    doc["accessors"][0]["count"] = json!(3);
    doc["meshes"][0]["primitives"][0] =
        json!({"attributes":{"POSITION":0,"TEXCOORD_0":6},"material":0});
    doc["materials"] = json!([{"name":"paint"}]);
    doc["skins"] = json!([]);
    doc["animations"] = json!([]);
    doc["scenes"][0]["nodes"] = json!([0, 1, 2, 3]);
    doc["nodes"] = json!([
        {"mesh":0, "name":"same"},
        {"mesh":0, "name":"same", "translation":[2,0,0], "scale":[-1,1,1]},
        {"mesh":0, "translation":[-2,0,0]},
        {"mesh":0, "translation":[300,0,0]},
        {"mesh":0}
    ]);
    (doc, bin)
}

fn load(doc: Value, bin: &[u8]) -> AuthoringMesh {
    AuthoringMesh::from_bytes(&pack_glb(doc, bin), "test.glb").unwrap()
}

#[test]
fn explicit_copy_preserves_mirrored_instance_ids_uvs_materials_and_shared_origin() {
    let (doc, bin) = instances();
    let bytes = pack_glb(doc, &bin);
    let playback = load_animated_glb_bytes(&bytes, "original.glb").unwrap();
    let source = AuthoringMesh::from_bytes(&bytes, "original.glb").unwrap();
    assert_eq!(source.static_inventory().nodes.len(), 4);
    assert_eq!(
        source.static_inventory().nodes[0].name.as_deref(),
        Some("same")
    );
    assert_eq!(source.static_inventory().nodes[2].name, None);
    assert!(matches!(source.classify("original", 0.5, 24, Some(256)),
        Class::PlaybackOnly { reasons } if reasons == [Reason::MissingJoints]));
    let frozen = source
        .static_parts(&[part("center", &[0]), part("sides", &[1, 2])])
        .unwrap();
    assert_eq!(frozen.glb.skinned_tris.len(), 3);
    let mirrored = &frozen.glb.skinned_tris[1].tri;
    assert_eq!(mirrored.pos, playback.base_mesh.triangles[1].pos);
    assert_eq!(mirrored.uv, playback.base_mesh.triangles[1].uv);
    assert_eq!(mirrored.uv[1], Vec2::new(1., 0.));
    assert_eq!(mirrored.provenance.unwrap().vertex_indices, [0, 2, 1]);
    let class = frozen.classify("copy", 0.5, 24, Some(256));
    let Class::Editable {
        document,
        provenance,
    } = class
    else {
        panic!("{class:?}")
    };
    assert_eq!(
        provenance.source_content_id,
        format!("{:016x}", voxlet_format::fnv1a_64(&bytes))
    );
    assert_eq!(provenance.joint_names, ["center", "sides"]);
    assert_eq!(provenance.joint_parents, [None, Some(0)]);
    assert_eq!(document.tags, ["imported-glb", "static-parts"]);
    assert!(document.actions.is_empty());
    let Representation::Surface(surface) = &document.representations["solid"] else {
        panic!()
    };
    assert_eq!(surface.nodes["sides"].offset, [0.; 3]);
    let mut seen = BTreeSet::new();
    for sample in &provenance.samples {
        let i = sample.tri.node_idx;
        seen.insert(i);
        let owner = usize::from(i != 0);
        assert_eq!(sample.joints[0] as usize, owner);
        assert_eq!(
            sample.tri.vertex_indices,
            if i == 1 { [0, 2, 1] } else { [0, 1, 2] }
        );
        let node = &surface.nodes[&provenance.joint_names[owner]];
        let Shape::Points { points } = &node.patches["material_0.paint"].shape else {
            panic!()
        };
        let pos = Vec3::from(points[&sample.point_id()].pos) / provenance.units_scale;
        let expected: Vec3 = playback.base_mesh.triangles[i]
            .pos
            .into_iter()
            .zip(sample.barycentric)
            .map(|(p, w)| p * w)
            .sum();
        assert!(pos.abs_diff_eq(expected, 1e-3));
    }
    assert_eq!(seen, BTreeSet::from([0, 1, 2]));
}

#[test]
fn default_skin_is_applied_once_and_motion_is_not_reused() {
    let (mut doc, bin) = two_bone_source();
    doc["nodes"][2]["translation"] = json!([0.4, 1.9, 0]);
    doc["nodes"][1]["rotation"] = json!([0., 0., 1., 0.]);
    let source = load(doc, &bin);
    let inventory = source.static_inventory().clone();
    assert_eq!(
        (inventory.source_joints, inventory.source_animations),
        (2, 1)
    );
    assert_eq!(inventory.nodes[0].triangles, 2);
    assert!(matches!(source.classify("body", 0.5, 24, Some(256)),
        Class::PlaybackOnly{reasons} if matches!(reasons[0], Reason::NonIdentityRestRotation{..})));
    let frozen = source.static_parts(&[part("whole", &[0])]).unwrap();
    assert_eq!(frozen.static_inventory(), &inventory);
    assert!(frozen.glb.skinned_tris[1].tri.pos[0].abs_diff_eq(Vec3::new(-0.4, 0., -1.8), 1e-5));
    let class = frozen.classify("body", 0.5, 24, Some(256));
    let Class::Editable {
        document,
        provenance,
    } = class
    else {
        panic!("{class:?}")
    };
    assert!(document.actions.is_empty());
    assert_eq!(provenance.source_content_id, inventory.source_content_id);
    assert_eq!(provenance.joint_names, ["whole"]);
    assert!(provenance
        .samples
        .iter()
        .all(|s| s.joints[0] == 0 && s.weights[0] == 1.));
    assert!(frozen.static_parts(&[part("again", &[0])]).is_err());
}

#[test]
fn strict_mapping_rejects_duplicates_unknown_nodes_and_invalid_ids() {
    assert!(
        serde_json::from_value::<StaticPart>(json!({"part":"a","nodes":[0],"extra":true})).is_err()
    );
    let (doc, bin) = instances();
    for parts in [
        vec![],
        vec![part("a", &[])],
        vec![part("bad/name", &[0])],
        vec![part("a", &[0, 0])],
        vec![part("a", &[0]), part("a", &[1])],
        vec![part("a", &[0]), part("b", &[0])],
        vec![part("a", &[4])],
    ] {
        assert!(
            load(doc.clone(), &bin).static_parts(&parts).is_err(),
            "{parts:?}"
        );
    }
}

#[test]
fn unsupported_nodes_never_fall_back_or_block_an_independent_selection() {
    let (mut doc, bin) = instances();
    doc["meshes"][0]["weights"] = json!([1]);
    doc["nodes"][1]["weights"] = json!([0]);
    doc["meshes"]
        .as_array_mut()
        .unwrap()
        .push(json!({"primitives":[]}));
    doc["nodes"][2]["mesh"] = json!(1);
    doc["nodes"][3]["skin"] = json!(99);
    let mesh = load(doc.clone(), &bin);
    for i in [0, 2, 3] {
        assert!(mesh.static_inventory().nodes[i].reason.is_some());
        assert!(load(doc.clone(), &bin)
            .static_parts(&[part("bad", &[i])])
            .is_err());
    }
    assert!(mesh.static_parts(&[part("ok", &[1])]).is_ok());
    let (mut doc, bin) = two_bone_source();
    doc["skins"][0]["joints"] = json!([2, 99]);
    assert!(load(doc, &bin).static_parts(&[part("bad", &[0])]).is_err());
}

#[test]
fn each_requested_node_must_survive_sampling_even_when_grouped() {
    let (mut doc, bin) = instances();
    doc["nodes"][1]["scale"] = json!([1e-6, 1e-6, 1e-6]);
    let mesh = load(doc, &bin)
        .static_parts(&[part("group", &[0, 1])])
        .unwrap();
    assert!(matches!(
        mesh.classify("group", 0.5, 24, Some(255)),
        Class::PlaybackOnly { .. }
    ));
    assert!(matches!(mesh.classify("group", 0.5, 24, Some(256)),
        Class::PlaybackOnly{reasons} if matches!(&reasons[0], Reason::Unrepresentable{reason} if reason.contains("{1}"))));
}

// A closed shell and a smaller instance of the same geometry inside it.
// Subdivision puts the test above the exterior filter's small-mesh cutoff.
fn nested_shells() -> (Value, Vec<u8>) {
    let mut bin = Vec::new();
    for (u, v) in [(Vec3::X, Vec3::Y), (Vec3::Y, Vec3::Z), (Vec3::Z, Vec3::X)] {
        for sign in [-1., 1.] {
            let v = sign * v;
            for corner in [Vec3::ZERO, -u, -v, -u - v] {
                let a = u.cross(v) + corner;
                for p in [a, a + u, a + v, a + u, a + u + v, a + v] {
                    for x in p.to_array() {
                        bin.extend(x.to_le_bytes());
                    }
                }
            }
        }
    }
    let doc = json!({
        "asset":{"version":"2.0"}, "scene":0, "scenes":[{"nodes":[0,1]}],
        "nodes":[{"mesh":0}, {"mesh":0, "scale":[0.2,0.2,0.2]}],
        "buffers":[{"byteLength":bin.len()}],
        "bufferViews":[{"buffer":0,"byteLength":bin.len()}],
        "accessors":[{"bufferView":0,"componentType":5126,"count":bin.len()/12,"type":"VEC3"}],
        "materials":[{"name":"paint"}],
        "meshes":[{"primitives":[{"attributes":{"POSITION":0},"material":0}]}]
    });
    (doc, bin)
}

#[test]
fn only_explicit_static_copies_sample_a_fully_enclosed_instance() {
    let (doc, bin) = nested_shells();
    let mesh = load(doc.clone(), &bin)
        .static_parts(&[part("shell", &[0]), part("inside", &[1])])
        .unwrap();
    let (_, _, _, playback) = crate::pipelines::mesh::bake_animated_glb_to_surfel(
        &mesh.glb,
        "copy",
        32,
        Some(3000),
        false,
    );
    assert_eq!(playback.surfel_skinned_joints, 1);
    let Class::Editable {
        document,
        provenance,
    } = mesh.classify("copy", 0.5, 32, Some(3000))
    else {
        panic!("enclosed node lost");
    };
    assert!(provenance.samples.len() <= 3000);
    let Representation::Surface(surface) = &document.representations["solid"] else {
        panic!()
    };
    let Shape::Points { points } = &surface.nodes["inside"].patches["material_0.paint"].shape
    else {
        panic!()
    };
    assert!(!points.is_empty());
    for s in provenance.samples.iter().filter(|s| s.tri.node_idx == 1) {
        let tri = mesh
            .glb
            .skinned_tris
            .iter()
            .find(|t| t.tri.provenance == Some(s.tri))
            .unwrap();
        assert_eq!(s.joints[0], 1);
        let source: Vec3 = tri
            .tri
            .pos
            .into_iter()
            .zip(s.barycentric)
            .map(|(p, w)| p * w)
            .sum();
        let position = Vec3::from(points[&s.point_id()].pos) / provenance.units_scale;
        assert!(position.abs_diff_eq(source, 1e-3));
    }
    let grouped = load(doc, &bin)
        .static_parts(&[part("all", &[0, 1])])
        .unwrap();
    let Class::Editable { provenance, .. } = grouped.classify("copy", 0.5, 32, Some(3000)) else {
        panic!("grouped instances must both be covered");
    };
    assert!(provenance.samples.iter().any(|s| s.tri.node_idx == 1));
}

#[test]
fn enclosed_instances_still_require_opaque_area_and_budget() {
    let (mut doc, bin) = nested_shells();
    let parts = [part("all", &[0, 1])];
    let classify = |doc, cap| {
        load(doc, &bin)
            .static_parts(&parts)
            .unwrap()
            .classify("copy", 0.5, 32, Some(cap))
    };
    assert!(matches!(
        classify(doc.clone(), 255),
        Class::PlaybackOnly { .. }
    ));
    doc["meshes"] = json!([doc["meshes"][0], doc["meshes"][0]]);
    doc["nodes"][1]["mesh"] = json!(1);
    doc["meshes"][1]["primitives"][0]["material"] = json!(1);
    doc["materials"].as_array_mut().unwrap().push(json!({
        "alphaMode":"MASK","pbrMetallicRoughness":{"baseColorFactor":[1,1,1,0]}
    }));
    let assert_missing = |doc| {
        let Class::PlaybackOnly { reasons } = classify(doc, 3000) else {
            panic!("an unsampled insert cannot pass the node coverage check")
        };
        assert!(matches!(&reasons[0], Reason::Unrepresentable{reason} if reason.contains("{1}")));
    };
    assert_missing(doc.clone());
    doc["materials"][1]["alphaMode"] = json!("BLEND");
    doc["materials"][1]["pbrMetallicRoughness"]["roughnessFactor"] = json!(0.1);
    assert_missing(doc.clone());
    doc["materials"][1] = json!({});
    doc["nodes"][1]["scale"] = json!([1e-6, 1e-6, 1e-6]);
    assert_missing(doc);
}

#[test]
fn exposed_instances_keep_the_standard_sample_order_and_provenance() {
    let (mut doc, bin) = nested_shells();
    doc["nodes"][1]["translation"] = json!([1.1, 0, 0]);
    let mesh = load(doc, &bin)
        .static_parts(&[part("both", &[0, 1])])
        .unwrap();
    let Class::Editable {
        provenance: expected,
        ..
    } = crate::pipelines::mesh::classify_editable_glb_at("copy", &mesh.glb, 0.5, 32, Some(3000))
    else {
        panic!()
    };
    let Class::Editable { provenance, .. } = mesh.classify("copy", 0.5, 32, Some(3000)) else {
        panic!()
    };
    assert_eq!(expected, provenance);
}

#[test]
fn ordinary_animated_sampling_clamps_small_budgets_to_the_existing_floor() {
    let (doc, bin) = two_bone_source();
    let source = load(doc, &bin);
    let Class::Editable {
        provenance: low, ..
    } = source.classify("orig", 0.5, 24, Some(1))
    else {
        panic!()
    };
    let Class::Editable {
        provenance: floor, ..
    } = source.classify("orig", 0.5, 24, Some(256))
    else {
        panic!()
    };
    assert_eq!(low, floor);
}

#[test]
fn unsupported_geometry_and_missing_texture_do_not_freeze_playback_fallbacks() {
    let (source, bin) = instances();
    for (pointer, invalid) in [
        (
            "/meshes/0/primitives/0",
            json!({"attributes":{"POSITION":0},"mode":5}),
        ),
        ("/accessors/6/componentType", json!(5123)),
        (
            "/materials/0",
            json!({"pbrMetallicRoughness":{"baseColorTexture":{"index":0}}}),
        ),
    ] {
        let mut doc = source.clone();
        *doc.pointer_mut(pointer).unwrap() = invalid;
        assert!(
            load(doc, &bin).static_parts(&[part("bad", &[0])]).is_err(),
            "{pointer}"
        );
    }
    let (mut doc, bin) = two_bone_source();
    doc["accessors"][3]["sparse"] = json!({"count":1});
    assert!(load(doc, &bin).static_parts(&[part("bad", &[0])]).is_err());
}

mod coverage;
mod shading;
mod sources;
