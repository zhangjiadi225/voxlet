use super::*;
use crate::pipelines::mesh::tests::{pack_glb, two_bone_source};
use serde_json::json;

#[test]
fn identical_material_names_do_not_merge_primitives_or_recolor_the_other_patch() {
    let (mut input, bin) = two_bone_source();
    // Put both triangles on Hips. They have different material slots with the same
    // user label and color, so neither the joint nor the RGB is a unique selector.
    for accessor in 0..3 {
        input["accessors"][accessor]["count"] = json!(3);
    }
    let mut second = input["accessors"][0].clone();
    second["byteOffset"] = json!(36);
    input["accessors"].as_array_mut().unwrap().push(second);
    input["meshes"][0]["primitives"] = json!([
        {"material":0,"attributes":{"POSITION":0,"JOINTS_0":1,"WEIGHTS_0":2}},
        {"material":1,"attributes":{"POSITION":6,"JOINTS_0":1,"WEIGHTS_0":2}}
    ]);
    let mat = json!({"name":"paint/blue","pbrMetallicRoughness":{
        "metallicFactor":0.65,"roughnessFactor":0.3,"baseColorFactor":[0.4,0.5,0.7,1.0]}});
    input["materials"] = json!([mat, mat]);
    let bytes = pack_glb(input, &bin);
    let mesh = AuthoringMesh::from_bytes(&bytes, "pair.glb").unwrap();
    let classification = mesh.classify("pair", 0.5, 24, Some(256));
    let EditableImportClassification::Editable {
        document,
        provenance,
    } = classification
    else {
        panic!("expected editable pair, got {classification:?}");
    };
    let ungrouped = classify_editable_glb_at("pair", &mesh.glb, 0.5, 24, Some(256));
    let EditableImportClassification::Editable {
        provenance: original,
        ..
    } = ungrouped
    else {
        panic!()
    };
    assert_eq!(original, provenance);
    let id = &provenance.joint_names[0];
    let patch = "material_0.paint_blue";
    let other = "material_1.paint_blue";
    let edit = serde_json::from_value(json!({"op":"recolor_patch","part":id,"patch":patch,
        "rgb":[5,55,203],"roughness":0.82}))
    .unwrap();
    let edited = document.edited("solid", &[edit]).unwrap();
    assert_eq!(document.model_provenance, edited.model_provenance);
    let repr = |doc: &Document| serde_json::to_value(&doc.representations["solid"]).unwrap();
    let before = repr(&document);
    let after = repr(&edited);
    let before = &before["nodes"][id]["patches"];
    let after = &after["nodes"][id]["patches"];
    assert_eq!(before.as_object().unwrap().len(), 2);
    assert!(before[other].is_object());
    assert_eq!(before[other], after[other]);
    let points = before[patch]["shape"]["points"].as_object().unwrap();
    assert!(!points.is_empty());
    for (key, original) in points {
        let mut expected = original.clone();
        expected["material"]["rgb"] = json!([5, 55, 203]);
        expected["material"]["roughness"] = json!(0.82_f32);
        assert_eq!(after[patch]["shape"]["points"][key], expected);
    }
}
