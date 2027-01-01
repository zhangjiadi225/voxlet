use super::*;
use crate::pipelines::mesh::classify_editable_glb_at;

fn painted_mesh(primitives: Vec<Vec<Vec3>>, trim: Value) -> AuthoringMesh {
    let mut bin = Vec::new();
    let mut accessors = Vec::new();
    let mut faces = Vec::new();
    for (i, vertices) in primitives.into_iter().enumerate() {
        accessors.push(json!({
            "bufferView":0,"byteOffset":bin.len(),"componentType":5126,
            "count":vertices.len(),"type":"VEC3"
        }));
        faces.push(json!({"attributes":{"POSITION":i},"material":usize::from(i != 0)}));
        for point in vertices {
            for x in point.to_array() {
                bin.extend(x.to_le_bytes());
            }
        }
    }
    let doc = json!({
        "asset":{"version":"2.0"}, "scene":0, "scenes":[{"nodes":[0]}],
        "nodes":[{"mesh":0}],
        "buffers":[{"byteLength":bin.len()}],
        "bufferViews":[{"buffer":0,"byteLength":bin.len()}],
        "accessors":accessors,
        "materials":[{"pbrMetallicRoughness":{"baseColorFactor":[0,0,0,1]}},trim],
        "meshes":[{"primitives":faces}]
    });
    load(doc, &bin)
        .static_parts(&[part("whole", &[0])])
        .unwrap()
}

// A single flat triangle with a thin, separately painted strip along one edge.
// All three faces have the same normal. At this density the larger face wins
// every spacing conflict with the strip.
fn strip(material: Value) -> AuthoringMesh {
    let a = Vec3::X * 0.998;
    let b = Vec3::Y * 0.998;
    painted_mesh(
        vec![
            vec![Vec3::ZERO, a, b],
            vec![b, a, Vec3::X, b, Vec3::X, Vec3::Y],
        ],
        material,
    )
}

#[test]
fn only_static_parts_restore_one_pruned_sample_without_displacing_other_points() {
    let mesh = strip(json!({"name":"trim"}));
    let Class::Editable {
        provenance: before, ..
    } = classify_editable_glb_at("copy", &mesh.glb, 0.5, 24, Some(256))
    else {
        panic!()
    };
    assert!(before.samples.iter().all(|s| s.tri.primitive_idx == 0));
    let Class::Editable {
        document,
        provenance,
    } = mesh.classify("copy", 0.5, 24, Some(256))
    else {
        panic!()
    };
    assert_eq!(provenance.samples.len(), before.samples.len() + 1);
    assert!(provenance.samples.len() <= 256);
    let ids: BTreeSet<_> = provenance.samples.iter().map(|s| s.point_id()).collect();
    assert!(before.samples.iter().all(|s| ids.contains(&s.point_id())));
    let trim = provenance
        .samples
        .iter()
        .find(|s| s.tri.primitive_idx == 1)
        .unwrap();
    let Representation::Surface(surface) = &document.representations["solid"] else {
        panic!()
    };
    let Shape::Points { points } = &surface.nodes["whole"].patches["material_1.trim"].shape else {
        panic!()
    };
    assert_eq!(points.len(), 1);
    let tri = &mesh.glb.skinned_tris[1 + trim.tri.triangle_idx].tri;
    assert_eq!(tri.provenance, Some(trim.tri));
    let pos: Vec3 = tri
        .pos
        .into_iter()
        .zip(trim.barycentric)
        .map(|(p, w)| p * w)
        .sum();
    let actual = Vec3::from(points[&trim.point_id()].pos) / provenance.units_scale;
    assert!(actual.abs_diff_eq(pos, 1e-3));
}

#[test]
fn alpha_materials_keep_the_original_pruning_policy() {
    for mode in ["MASK", "BLEND"] {
        let mesh =
            strip(json!({"alphaMode":mode,"pbrMetallicRoughness":{"baseColorFactor":[1,1,1,0.8]}}));
        let Class::Editable { provenance, .. } = mesh.classify("copy", 0.5, 24, Some(256)) else {
            panic!()
        };
        assert!(provenance.samples.iter().all(|s| s.tri.primitive_idx == 0));
    }
}

#[test]
fn more_primitives_than_slots_never_displace_points_or_exceed_the_cap() {
    let mut faces = Vec::new();
    for x in 0..12 {
        for y in 0..12 {
            let p = Vec3::new(x as f32, y as f32, 0.);
            let a = p + Vec3::X;
            let b = p + Vec3::Y;
            faces.push(vec![p, a, b]);
            faces.push(vec![a, a + Vec3::Y, b]);
        }
    }
    let mesh = painted_mesh(faces, json!({}));
    let Class::Editable {
        provenance: before, ..
    } = classify_editable_glb_at("copy", &mesh.glb, 0.5, 24, Some(256))
    else {
        panic!()
    };
    assert!(before.samples.len() < 256);
    let Class::Editable { provenance, .. } = mesh.classify("copy", 0.5, 24, Some(256)) else {
        panic!()
    };
    assert_eq!(provenance.samples.len(), 256);
    let ids: BTreeSet<_> = provenance.samples.iter().map(|s| s.point_id()).collect();
    assert!(before.samples.iter().all(|s| ids.contains(&s.point_id())));
}

#[test]
fn an_enclosed_primitive_of_an_exposed_node_remains_filtered() {
    let (doc, bin) = nested_shells();
    let source = load(doc, &bin);
    let shell: Vec<_> = source
        .glb
        .base_mesh
        .triangles
        .iter()
        .filter(|t| t.provenance.unwrap().node_idx == 0)
        .flat_map(|t| t.pos)
        .collect();
    let insert = shell.iter().map(|p| *p * 0.2).collect();
    let mesh = painted_mesh(vec![shell, insert], json!({}));
    let Class::Editable { provenance, .. } = mesh.classify("copy", 0.5, 32, Some(3000)) else {
        panic!()
    };
    assert!(provenance.samples.iter().all(|s| s.tri.primitive_idx == 0));
}
