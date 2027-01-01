use super::*;

fn scaled_skin(x_scale: f32) -> (Value, Vec<u8>) {
    let (mut doc, mut bin) = two_bone_source();
    for i in 0..3 {
        doc["accessors"][i]["count"] = json!(3);
    }
    // A face with source normal (1,1,0) / sqrt(2). glTF Y becomes Voxlet Z.
    for (i, v) in [0f32, 0., 0., 0., 0., 1., 1., -1., 0.]
        .into_iter()
        .enumerate()
    {
        bin[4 * i..4 * i + 4].copy_from_slice(&v.to_le_bytes());
    }
    let offset = bin.len();
    for _ in 0..3 {
        for n in Vec3::new(1., 1., 0.).normalize().to_array() {
            bin.extend(n.to_le_bytes());
        }
    }
    doc["bufferViews"]
        .as_array_mut()
        .unwrap()
        .push(json!({"buffer":0,"byteOffset":offset,"byteLength":36}));
    doc["accessors"]
        .as_array_mut()
        .unwrap()
        .push(json!({"bufferView":6,"componentType":5126,"count":3,"type":"VEC3"}));
    doc["meshes"][0]["primitives"][0]["attributes"]["NORMAL"] = json!(6);
    doc["nodes"][1]["scale"] = json!([x_scale, 1, 1]);
    (doc, bin)
}

#[test]
fn inverse_transpose_is_applied_only_to_the_frozen_copy() {
    for scale in [2., -2.] {
        let (doc, bin) = scaled_skin(scale);
        let playback = load_animated_glb_bytes(&pack_glb(doc.clone(), &bin), "control").unwrap();
        let original = &playback.base_mesh.triangles[0];
        assert!(original.norm[0].abs_diff_eq(Vec3::new(scale, 0., 1.).normalize(), 1e-6));
        let frozen = load(doc, &bin).static_parts(&[part("body", &[0])]).unwrap();
        let tri = &frozen.glb.skinned_tris[0].tri;
        let expected = Vec3::new(1. / scale, 0., 1.).normalize();
        assert!(tri.norm.iter().all(|n| n.abs_diff_eq(expected, 1e-6)));
        let [a, b, c] = tri.pos;
        assert!((b - a).cross(c - a).normalize().abs_diff_eq(expected, 1e-6));
        let indices = if scale < 0. { [0, 2, 1] } else { [0, 1, 2] };
        assert_eq!(tri.provenance.unwrap().vertex_indices, indices);
        assert_eq!(tri.pos, indices.map(|i| original.pos[i]));
        let Class::Editable { document, .. } = frozen.classify("scaled", 0.5, 24, Some(256)) else {
            panic!()
        };
        let Representation::Surface(model) = &document.representations["solid"] else {
            panic!()
        };
        let Shape::Points { points } = &model.nodes["body"].patches["surface"].shape else {
            panic!()
        };
        assert!(points
            .values()
            .all(|p| Vec3::from(p.normal).dot(expected) > 0.999));
    }
}

#[test]
fn skin_blends_per_joint_normal_matrices_and_recomputes_absent_normals_from_the_pose() {
    let (mut doc, mut bin) = scaled_skin(2.);
    doc["nodes"][2]["scale"] = json!([1, 2, 1]);
    let off = doc["bufferViews"][2]["byteOffset"].as_u64().unwrap() as usize;
    for i in 0..3 {
        for j in 0..2 {
            let p = off + 16 * i + 4 * j;
            bin[p..p + 4].copy_from_slice(&0.5f32.to_le_bytes());
        }
    }
    let frozen = load(doc, &bin).static_parts(&[part("body", &[0])]).unwrap();
    assert!(
        frozen.glb.skinned_tris[0].tri.norm[0].abs_diff_eq(Vec3::new(2., 0., 3.).normalize(), 1e-6)
    );

    let (mut doc, mut bin) = two_bone_source();
    doc["nodes"][2]["translation"] = json!([0.4, 0.9, 1.]);
    let joint_off = doc["bufferViews"][1]["byteOffset"].as_u64().unwrap() as usize;
    bin[joint_off + 8] = 0; // Only the last corner of the first face moves.
    let frozen = load(doc, &bin).static_parts(&[part("body", &[0])]).unwrap();
    let tri = &frozen.glb.skinned_tris[0].tri;
    let [a, b, c] = tri.pos;
    let face = (b - a).cross(c - a).normalize();
    assert!(tri.norm.iter().all(|n| n.abs_diff_eq(face, 1e-6)));
}

#[test]
fn singular_transforms_and_negative_weights_cannot_be_frozen() {
    let (doc, bin) = scaled_skin(0.);
    assert!(load(doc, &bin).static_parts(&[part("bad", &[0])]).is_err());
    let (mut doc, bin) = instances();
    doc["nodes"][0]["scale"] = json!([1, 1, 0]);
    assert!(load(doc, &bin).static_parts(&[part("bad", &[0])]).is_err());
    let (doc, mut bin) = scaled_skin(1.);
    let off = doc["bufferViews"][2]["byteOffset"].as_u64().unwrap() as usize;
    bin[off + 4..off + 8].copy_from_slice(&(-0.1f32).to_le_bytes());
    assert!(load(doc, &bin).static_parts(&[part("bad", &[0])]).is_err());
}

#[test]
fn only_shared_texture_transforms_can_be_frozen() {
    let (mut doc, mut bin) = instances();
    let mut png = std::io::Cursor::new(Vec::new());
    image::RgbaImage::new(2, 2)
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    doc["bufferViews"]
        .as_array_mut()
        .unwrap()
        .push(json!({"buffer":0,"byteOffset":bin.len(),"byteLength":png.position()}));
    bin.extend(png.into_inner());
    doc["images"] = json!([{"bufferView":7,"mimeType":"image/png"}]);
    doc["textures"] = json!([{"source":0}]);
    let info = json!({"index":0,"extensions":{"KHR_texture_transform":{"scale":[0.25,1.0],"offset":[0,0.5]}}});
    doc["materials"][0] = json!({"pbrMetallicRoughness":{"baseColorTexture":info,"metallicRoughnessTexture":info},"emissiveTexture":info});
    assert!(load(doc.clone(), &bin)
        .static_parts(&[part("ok", &[0])])
        .is_ok());
    for (axis, wrap, expected) in [
        ("wrapS", 33071, true),
        ("wrapT", 33648, true),
        ("wrapS", 10497, false),
    ] {
        let mut changed = doc.clone();
        changed["textures"][0]["sampler"] = json!(0);
        changed["samplers"] = json!([{}]);
        changed["samplers"][0][axis] = json!(wrap);
        let mesh = load(changed, &bin);
        assert_eq!(mesh.static_inventory().nodes[0].non_repeat_wrap, expected);
        assert!(mesh.static_parts(&[part("ok", &[0])]).is_ok());
    }
    for path in ["/materials/0/pbrMetallicRoughness/metallicRoughnessTexture/extensions/KHR_texture_transform/scale",
        "/materials/0/emissiveTexture/extensions/KHR_texture_transform/offset",
        "/materials/0/pbrMetallicRoughness/baseColorTexture/extensions/KHR_texture_transform/offset"] {
        let mut changed=doc.clone();
        *changed.pointer_mut(path).unwrap()=json!([0.,1.]);
        let err=load(changed,&bin).static_parts(&[part("bad",&[0])]).err().unwrap();
        assert!(err.contains("texture transform"),"{err}");
    }
}

#[test]
fn millimetre_units_preserve_rigid_rotation_and_unlit_markers() {
    for extension in ["KHR_materials_unlit", "VRMC_materials_mtoon"] {
        let (mut doc, bin) = instances();
        doc["materials"][0]["extensions"][extension] = json!({});
        doc["nodes"][0]["scale"] = json!([0.001, 0.001, 0.001]);
        doc["nodes"][0]["rotation"] =
            json!(Quat::from_rotation_x(std::f32::consts::FRAC_PI_2).to_array());
        let playback = load_animated_glb_bytes(&pack_glb(doc.clone(), &bin), "control").unwrap();
        assert!(playback.base_mesh.triangles[0].norm[0].abs_diff_eq(-Vec3::Y, 1e-6));
        let mesh = load(doc, &bin);
        assert!(mesh.static_inventory().nodes[0].unlit_material);
        let frozen = mesh.static_parts(&[part("body", &[0])]).unwrap();
        assert!(frozen.glb.skinned_tris[0]
            .tri
            .norm
            .iter()
            .all(|n| n.abs_diff_eq(-Vec3::Z, 1e-6)));
    }
}

#[test]
fn truncated_attributes_and_compressed_normals_do_not_freeze_reader_defaults() {
    let (doc, bin) = scaled_skin(2.);
    for (view, attr) in [
        (0, "POSITION"),
        (1, "JOINTS_0"),
        (2, "WEIGHTS_0"),
        (6, "NORMAL"),
    ] {
        let mut corrupt = doc.clone();
        corrupt["bufferViews"][view]["byteLength"] = json!(1);
        let mesh = load(corrupt, &bin);
        let node = &mesh.static_inventory().nodes[0];
        assert!(!node.unlit_material);
        assert!(
            node.reason
                .as_ref()
                .is_some_and(|reason| reason.contains(attr)),
            "{node:?}"
        );
        assert!(mesh.static_parts(&[part("body", &[0])]).is_err());
    }
    let mut compressed = doc;
    compressed["accessors"][6]["componentType"] = json!(5122);
    assert!(load(compressed, &bin)
        .static_parts(&[part("bad", &[0])])
        .is_err());
    let (mut doc, bin) = instances();
    doc["bufferViews"][6]["byteLength"] = json!(8);
    assert!(load(doc, &bin).static_parts(&[part("bad", &[0])]).is_err());
}

#[test]
fn singular_blend_is_rejected_even_when_the_individual_joints_are_invertible() {
    let (mut doc, mut bin) = scaled_skin(1.);
    doc["nodes"][2]["rotation"] = json!([1., 0., 0., 0.]);
    // Halfway between identity and a half-turn about X, Y and Z collapse.
    // Only the first corner has this invalid blend, so the triangle has area.
    let off = doc["bufferViews"][2]["byteOffset"].as_u64().unwrap() as usize;
    bin[off..off + 4].copy_from_slice(&0.5f32.to_le_bytes());
    bin[off + 4..off + 8].copy_from_slice(&0.5f32.to_le_bytes());
    let mesh = load(doc, &bin);
    assert!(mesh.static_inventory().nodes[0]
        .reason
        .as_ref()
        .is_some_and(|msg| msg.contains("skin blend")));
    assert!(mesh.static_parts(&[part("bad", &[0])]).is_err());
}
