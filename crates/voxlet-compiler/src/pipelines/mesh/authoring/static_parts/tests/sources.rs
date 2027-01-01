use super::*;

fn with_external(doc: &mut Value, bin: &[u8]) {
    doc["buffers"] = json!([
        {"byteLength":bin.len()},
        {"byteLength":bin.len(),"uri":"other.bin"}
    ]);
}

#[test]
fn a_second_buffer_cannot_alias_the_glb_even_at_the_same_offset() {
    let (mut doc, bin) = instances();
    with_external(&mut doc, &bin);
    doc["meshes"]
        .as_array_mut()
        .unwrap()
        .push(json!({"primitives":[{"attributes":{"POSITION":7}}]}));
    doc["nodes"][1]["mesh"] = json!(1);
    doc["bufferViews"]
        .as_array_mut()
        .unwrap()
        .push(json!({"buffer":1,"byteOffset":0,"byteLength":36}));
    doc["accessors"]
        .as_array_mut()
        .unwrap()
        .push(json!({"bufferView":7,"componentType":5126,"count":3,"type":"VEC3"}));
    let source = load(doc.clone(), &bin);
    assert!(source.static_inventory().nodes[1].reason.is_some());
    assert!(source.static_parts(&[part("external", &[1])]).is_err());
    let frozen = load(doc.clone(), &bin)
        .static_parts(&[part("local", &[0])])
        .unwrap();
    assert!(matches!(
        frozen.classify("local", 0.5, 24, Some(256)),
        Class::Editable { .. }
    ));
    doc["buffers"][0]["uri"] = json!("first.bin");
    assert!(load(doc, &bin).static_parts(&[part("bad", &[0])]).is_err());
}

#[test]
fn external_indices_and_texture_data_are_distinct_from_the_bin_chunk() {
    let (mut doc, mut bin) = instances();
    doc["bufferViews"]
        .as_array_mut()
        .unwrap()
        .push(json!({"buffer":0,"byteOffset":bin.len(),"byteLength":3}));
    bin.extend([0, 1, 2, 0]);
    doc["accessors"]
        .as_array_mut()
        .unwrap()
        .push(json!({"bufferView":7,"componentType":5121,"count":3,"type":"SCALAR"}));
    doc["meshes"][0]["primitives"][0]["indices"] = json!(7);
    let mut png = std::io::Cursor::new(Vec::new());
    image::RgbaImage::new(2, 2)
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    doc["bufferViews"]
        .as_array_mut()
        .unwrap()
        .push(json!({"buffer":0,"byteOffset":bin.len(),"byteLength":png.position()}));
    bin.extend(png.into_inner());
    doc["images"] = json!([{"bufferView":8,"mimeType":"image/png"}]);
    doc["textures"] = json!([{"source":0}]);
    doc["materials"][0] = json!({"pbrMetallicRoughness":{"baseColorTexture":{"index":0}}});
    with_external(&mut doc, &bin);
    assert!(load(doc.clone(), &bin)
        .static_parts(&[part("local", &[0])])
        .is_ok());
    for i in 6..=8 {
        let mut changed = doc.clone();
        changed["bufferViews"][i]["buffer"] = json!(1);
        assert!(
            load(changed, &bin)
                .static_parts(&[part("bad", &[0])])
                .is_err(),
            "view {i}"
        );
    }
}

#[test]
fn only_buffers_used_in_the_current_rest_pose_are_required() {
    let (mut doc, bin) = two_bone_source();
    with_external(&mut doc, &bin);
    for i in 0..=5 {
        let mut changed = doc.clone();
        changed["bufferViews"][i]["buffer"] = json!(1);
        let result = load(changed, &bin).static_parts(&[part("body", &[0])]);
        // The last two accessors are for animation only.
        assert_eq!(result.is_ok(), i >= 4, "view {i}");
    }
}

#[test]
fn selected_empty_scene_must_not_reveal_other_scene_nodes() {
    let (mut doc, bin) = instances();
    doc["scenes"] = json!([{"nodes":[0,1,2,3]},{}]);
    doc["scene"] = json!(1);
    // The normal playback reader still uses its original fallback.
    let playback = load_animated_glb_bytes(&pack_glb(doc.clone(), &bin), "legacy").unwrap();
    assert_eq!(playback.base_mesh.triangles.len(), 5);
    let mesh = load(doc.clone(), &bin);
    assert!(mesh.static_inventory().nodes.is_empty());
    assert!(mesh.static_parts(&[part("other", &[0])]).is_err());
    doc["scene"] = json!(0);
    assert_eq!(load(doc, &bin).static_inventory().nodes.len(), 4);
}
