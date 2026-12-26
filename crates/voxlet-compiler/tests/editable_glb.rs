#[test]
fn editable_glb_classifier_accepts_rigid_and_rejects_multi_weight_without_downgrade() {
    use glam::{Mat4, Vec2, Vec3};
    use voxlet_compiler::pipelines::mesh::{
        classify_editable_glb_at, AlphaMode, BakedTriangle, EditableImportClassification,
        EditableRejectionReason, GlbJointSpec, LoadedAnimatedGlb, LoadedMesh, SkinnedBakedTriangle,
    };

    let make_tri = |weights: [f32; 4], joints: [u16; 4]| SkinnedBakedTriangle {
        tri: BakedTriangle {
            pos: [Vec3::ZERO, Vec3::X, Vec3::Y],
            norm: [Vec3::Z; 3],
            uv: [Vec2::ZERO; 3],
            color: [[1.0; 4]; 3],
            base_color: [0.8, 0.7, 0.6, 1.0],
            texture_idx: None,
            metallic_factor: 0.0,
            roughness_factor: 0.6,
            mr_texture_idx: None,
            emissive_factor: [0.0; 3],
            emissive_texture_idx: None,
            uv_scale: Vec2::ONE,
            uv_offset: Vec2::ZERO,
            alpha_mode: AlphaMode::Opaque,
            alpha_cutoff: 0.5,
            is_glass: false,
            double_sided: false,
            is_unlit: false,
            provenance: None,
        },
        joints: [joints; 3],
        weights: [weights; 3],
    };
    let joint = |idx: usize, name: &str, parent: Option<usize>| GlbJointSpec {
        node_idx: idx,
        name: name.into(),
        parent_joint_idx: parent,
        rest_translation: [0.0; 3],
        rest_rotation: [0.0, 0.0, 0.0, 1.0],
        rest_scale: [1.0; 3],
        inverse_bind_matrix: Mat4::IDENTITY,
    };

    let rigid_glb = LoadedAnimatedGlb {
        base_mesh: LoadedMesh {
            triangles: vec![],
            textures: vec![],
        },
        skinned_tris: vec![make_tri([1.0, 0.0, 0.0, 0.0], [0, 0, 0, 0])],
        joints: vec![joint(0, "root", None)],
        animations: vec![],
        source_content_id: "0123456789abcdef".into(),
        unsupported_channels: vec![],
    };
    let EditableImportClassification::Editable {
        document,
        provenance,
    } = classify_editable_glb_at("rigid_model", &rigid_glb, 0.5, 24, Some(256))
    else {
        panic!("expected rigid GLB to be editable");
    };
    assert!(document.validate().is_ok());
    assert!(provenance.samples.len() > 1);
    assert_eq!(document.model_provenance.as_ref(), Some(&provenance));

    use serde_json::json;
    use voxlet_compiler::{
        entity::{Document, Representation, SourceMap},
        media::storage::ScratchDir,
        pipelines::{mesh::detect_topology_change, surface::JointBinding},
    };
    let rigid_edit = document
        .edited(
            "solid",
            &[
                serde_json::from_value(json!({"op":"set_joint","part":"root","axis":[0,1,0]}))
                    .unwrap(),
            ],
        )
        .unwrap();
    let rigid_root = ScratchDir::new(&std::env::temp_dir()).unwrap();
    rigid_edit.build(rigid_root.path(), None).unwrap();
    let reopened =
        Document::read_source(rigid_root.path(), &rigid_edit.revision().unwrap()).unwrap();
    assert_eq!(
        reopened.encode("solid").unwrap().preview,
        rigid_edit.encode("solid").unwrap().preview
    );
    let mut blend = rigid_glb.clone();
    blend.joints.push(joint(1, "tip", Some(0)));
    blend.skinned_tris = vec![make_tri([0.5, 0.5, 0., 0.], [0, 1, 0, 0])];
    let editable = classify_editable_glb_at("blend", &blend, 0.5, 60, Some(1600));
    let EditableImportClassification::Editable {
        document,
        provenance: source,
    } = editable
    else {
        panic!("{editable:?}")
    };
    let Representation::Surface(ref model) = document.representations["solid"] else {
        unreachable!()
    };
    assert!(matches!(
        model.nodes["tip"].binding,
        JointBinding::Blend { .. }
    ));
    assert!(!detect_topology_change(&source, &provenance).same_topology);
    let decoded = document.encode("solid").unwrap().decode().unwrap();
    let SourceMap::Surface { parts } = &decoded.locations else {
        unreachable!()
    };
    let map = &parts["tip"];
    let points = &decoded.bundle.surfels[0];
    let by_id: std::collections::BTreeMap<_, _> = source
        .samples
        .iter()
        .map(|sample| (sample.point_id(), sample))
        .collect();
    assert_eq!(points.point_count(), by_id.len());
    for (i, address) in map.points.iter().enumerate() {
        let original = by_id[map.point_id(address).unwrap()];
        let expected = (Vec3::new(original.barycentric[1], original.barycentric[2], 0.)
            - Vec3::from(source.origin_offset))
            * source.units_scale;
        let actual =
            Vec3::from(points.unpack_point(points.points[i]).pos) + Vec3::from(map.rest_origin);
        assert!(actual.distance(expected) < 0.003);
        assert!((points.unpack_skin_influence(i).unwrap().weights[1] - 0.5).abs() < 0.005);
    }
    // Existing safety rule: do not reparent or move the pivot under a blend.
    assert!(document
        .edited(
            "solid",
            &[
                serde_json::from_value(json!({"op":"set_joint","part":"tip","pivot":[0,1,0]}))
                    .unwrap()
            ]
        )
        .is_err());
    let edited=document.edited("solid",&[serde_json::from_value(json!({"op":"animate","part":"tip","action":"bend","beats_ms":[0,250,500],"local":true,"track":{"kind":"trs","keys":[
          {"ms":0,"translation":[0,0,0],"rotation_quat":[0,0,0,1],"scale":[1,1,1]},
          {"ms":250,"translation":[0,0,0],"rotation_quat":[0,0,0.38268343,0.92387953],"scale":[1,1,1]},
          {"ms":500,"translation":[0,0,0],"rotation_quat":[0,0,0,1],"scale":[1,1,1]}]}})).unwrap()]).unwrap();
    let tmp = ScratchDir::new(&std::env::temp_dir()).unwrap();
    edited.build(tmp.path(), None).unwrap();
    let revision = edited.revision().unwrap();
    let restored = Document::read_source(tmp.path(), &revision).unwrap();
    assert_eq!(restored.model_provenance.as_ref(), Some(&source));
    assert_eq!(
        restored.encode("solid").unwrap().preview,
        edited.encode("solid").unwrap().preview
    );
    let archive = edited.archive(None).unwrap();
    let bytes = &archive.files[&format!("sources/{revision}.json")];
    let manifest: serde_json::Value = serde_json::from_slice(bytes).unwrap();
    let sample_group = manifest["groups"]
        .as_array()
        .unwrap()
        .iter()
        .find(|group| group.get("samples").is_some())
        .unwrap();
    let bad = sample_group["blocks"][0].as_str().unwrap();
    assert!(Document::decode_source(bytes, Some(&revision), |id| {
        if id == bad {
            return Ok(vec![0]);
        }
        Ok(archive.files[&format!("sources/blocks/{id}.json")].clone())
    })
    .is_err());
    let mut changed = blend.clone();
    changed.skinned_tris[0].tri.pos.swap(0, 1);
    let EditableImportClassification::Editable {
        provenance: new, ..
    } = classify_editable_glb_at("blend", &changed, 0.5, 24, Some(256))
    else {
        panic!()
    };
    assert!(!detect_topology_change(&source, &new).same_topology);
    let mut inexact = blend.clone();
    inexact.skinned_tris[0].weights[0] = [0.2, 0.8, 0., 0.];
    assert!(matches!(
        classify_editable_glb_at("blend", &inexact, 0.5, 24, Some(256)),
        EditableImportClassification::PlaybackOnly { .. }
    ));

    let multi_glb = LoadedAnimatedGlb {
        base_mesh: LoadedMesh {
            triangles: vec![],
            textures: vec![],
        },
        skinned_tris: vec![make_tri([0.5, 0.3, 0.2, 0.0], [0, 1, 2, 0])],
        joints: vec![
            joint(0, "root", None),
            joint(1, "mid", Some(0)),
            joint(2, "tip", Some(1)),
        ],
        animations: vec![],
        source_content_id: "fedcba9876543210".into(),
        unsupported_channels: vec![],
    };
    match classify_editable_glb_at("multi_model", &multi_glb, 0.5, 24, Some(256)) {
        EditableImportClassification::PlaybackOnly { reasons } => {
            assert!(reasons.iter().any(|r| matches!(
                r,
                EditableRejectionReason::MultiWeightInfluence { count: 3, .. }
            )))
        }
        EditableImportClassification::Editable { .. } => {
            panic!("multi-weight GLB must never downgrade silently to editable rigid");
        }
    }
}
