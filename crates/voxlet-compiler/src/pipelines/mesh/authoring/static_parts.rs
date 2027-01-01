//! Explicitly freeze only confirmed mesh-node instances. The source inventory
//! describes the original file even after its rig has been replaced.
use super::AuthoringMesh;
use crate::pipelines::mesh::{BakedTriangle, GlbJointSpec, SkinnedBakedTriangle};
use glam::{Mat4, Quat, Vec2};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

/// One rigid part and the active-scene glTF mesh nodes it owns. Node indices
/// address instances, so two nodes referencing the same mesh remain distinct.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StaticPart {
    pub part: String,
    pub nodes: Vec<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StaticNode {
    pub node_idx: usize,
    pub name: Option<String>,
    pub mesh_idx: usize,
    pub triangles: usize,
    /// At least one material used unlit or MToon shading before surface sampling.
    pub unlit_material: bool,
    /// The point sampler repeats UVs. A different source wrap mode may
    /// select another texel at the atlas boundary.
    pub non_repeat_wrap: bool,
    /// A non-null reason prevents selecting this instance for a static copy.
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct StaticInventory {
    pub source_content_id: String,
    /// Distinct joint nodes declared by source skins, before rig conversion.
    pub source_joints: usize,
    /// All declared animation clips, including unsupported channels.
    pub source_animations: usize,
    pub nodes: Vec<StaticNode>,
}

impl AuthoringMesh {
    /// Lists mesh instances in the active scene, in original node index order.
    pub fn static_inventory(&self) -> &StaticInventory {
        &self.metadata.inventory
    }

    /// Replace skin, clips and other unselected geometry with the explicitly
    /// chosen default-pose surfaces. All parts share the original world origin.
    /// The first part is the root and all other parts are direct children.
    /// Call `classify` afterwards to verify coverage and encode the copy.
    pub fn static_parts(mut self, parts: &[StaticPart]) -> Result<Self, String> {
        if !self.metadata.selected_nodes.is_empty() {
            return Err("static parts require the original source mesh".into());
        }
        if parts.is_empty() {
            return Err("expected at least one static part".into());
        }

        let mut owners = BTreeMap::new();
        let mut names = BTreeSet::new();
        let nodes = &self.metadata.inventory.nodes;
        let mut joints = Vec::with_capacity(parts.len());
        for (index, part) in parts.iter().enumerate() {
            let joint = u16::try_from(index).map_err(|_| "too many static parts")?;
            crate::media::storage::check_id(&part.part).map_err(|e| e.to_string())?;
            if !names.insert(&part.part) {
                return Err(format!("duplicate static part {:?}", part.part));
            }
            if part.nodes.is_empty() {
                return Err(format!("static part {:?} has no nodes", part.part));
            }
            for &node_idx in &part.nodes {
                let i = nodes
                    .binary_search_by_key(&node_idx, |n| n.node_idx)
                    .map_err(|_| {
                        format!("node {node_idx} is not a mesh node in the active glTF scene")
                    })?;
                if let Some(reason) = &nodes[i].reason {
                    return Err(format!("node {node_idx} cannot be frozen: {reason}"));
                }
                if owners.insert(node_idx, joint).is_some() {
                    return Err(format!(
                        "static node {node_idx} was assigned more than once"
                    ));
                }
            }
            joints.push(GlbJointSpec {
                node_idx: part.nodes[0],
                name: part.part.clone(),
                parent_joint_idx: (index != 0).then_some(0),
                rest_translation: [0.; 3],
                rest_rotation: Quat::IDENTITY.to_array(),
                rest_scale: [1.; 3],
                inverse_bind_matrix: Mat4::IDENTITY,
            });
        }

        // base_mesh already applies the default-pose skin or node world matrix.
        // Keep per-instance provenance and the original material/texture table.
        let baked = &mut self.glb.skinned_tris;
        baked.clear();
        self.glb.base_mesh.triangles.retain(|tri| {
            let Some(&joint) = tri.provenance.and_then(|src| owners.get(&src.node_idx)) else {
                return false;
            };
            baked.push(SkinnedBakedTriangle {
                tri: tri.clone(),
                joints: [[joint, 0, 0, 0]; 3],
                weights: [[1., 0., 0., 0.]; 3],
            });
            true
        });
        self.glb.joints = joints;
        self.glb.animations.clear();
        self.glb.unsupported_channels.clear();
        self.metadata.selected_nodes = owners.into_keys().collect();
        Ok(self)
    }
}

impl StaticInventory {
    pub(crate) fn describe(&mut self, doc: &Value, source_content_id: &str) {
        self.source_content_id = source_content_id.to_owned();
        self.source_joints = doc["skins"]
            .as_array()
            .into_iter()
            .flatten()
            .flat_map(|skin| skin["joints"].as_array().into_iter().flatten())
            .filter_map(Value::as_u64)
            .collect::<BTreeSet<_>>()
            .len();
        self.source_animations = doc["animations"].as_array().map_or(0, Vec::len);
    }

    /// Only the authoring loader requests this additional metadata. The
    /// playback loader keeps the original base triangles unchanged.
    pub(crate) fn record_node(
        &mut self,
        doc: &Value,
        node_idx: usize,
        mesh_idx: usize,
        triangles: &mut [BakedTriangle],
        mirrored: bool,
        problem: Option<&str>,
    ) {
        for tri in &mut *triangles {
            if let Some(src) = &mut tri.provenance {
                src.node_idx = node_idx;
                if mirrored {
                    // push_transformed already swapped positions, UVs and colors.
                    src.vertex_indices.swap(1, 2);
                }
            }
        }
        let node = &doc["nodes"][node_idx];
        let mut non_repeat_wrap = false;
        let reason = problem
            .or_else(|| geometry_problem(doc, node, mesh_idx, triangles, &mut non_repeat_wrap));
        self.nodes.push(StaticNode {
            node_idx,
            name: node["name"].as_str().map(String::from),
            mesh_idx,
            triangles: triangles.len(),
            unlit_material: triangles.iter().any(|t| t.is_unlit),
            non_repeat_wrap,
            reason: reason.map(String::from),
        });
    }
}

fn texture_pair(transform: &Value, key: &str, default: Vec2) -> Option<Vec2> {
    let Some(pair) = transform.get(key) else {
        return Some(default);
    };
    let [x, y] = pair.as_array()?.as_slice() else {
        return None;
    };
    let v = Vec2::new(x.as_f64()? as f32, y.as_f64()? as f32);
    v.is_finite().then_some(v)
}

// The reader and source_content_id cover the GLB bytes only. A view in a
// different buffer can have exactly the same offsets and even decode cleanly.
pub(super) fn embedded_view(doc: &Value, source: &Value) -> bool {
    let Some(index) = source["bufferView"].as_u64() else {
        return false;
    };
    doc["bufferViews"][index as usize]["buffer"] == 0 && doc["buffers"][0].get("uri").is_none()
}

// Playback may skip unsupported geometry, substitute missing attributes or
// ignore nonzero default morphs. A selected source must have a known rest pose.
fn geometry_problem(
    doc: &Value,
    node: &Value,
    mesh_idx: usize,
    triangles: &[BakedTriangle],
    non_repeat_wrap: &mut bool,
) -> Option<&'static str> {
    if triangles.is_empty() {
        return Some("mesh has no triangles");
    }
    let mesh = &doc["meshes"][mesh_idx];
    let weights = node.get("weights").or_else(|| mesh.get("weights"));
    if weights.is_some_and(|w| {
        !w.as_array()
            .is_some_and(|a| a.iter().all(|v| v.as_f64() == Some(0.)))
    }) {
        return Some("unsupported default morph weights");
    }
    if node["extensions"].get("EXT_mesh_gpu_instancing").is_some() {
        return Some("GPU-instanced geometry is unsupported");
    }
    let mut expected = 0;
    for prim in mesh["primitives"].as_array().into_iter().flatten() {
        if prim["mode"].as_u64().unwrap_or(4) != 4 {
            return Some("only triangle primitives can be frozen");
        }
        let attrs = &prim["attributes"];
        if node.get("skin").is_some()
            && (attrs.get("JOINTS_0").is_none()
                || attrs.get("WEIGHTS_0").is_none()
                || attrs.get("JOINTS_1").is_some()
                || attrs.get("WEIGHTS_1").is_some())
        {
            return Some("skin must supply one joint/weight set");
        }
        let accessor =
            |index: &Value| &doc["accessors"][index.as_u64().unwrap_or(u64::MAX) as usize];
        let pos = accessor(&attrs["POSITION"]);
        if pos["componentType"] != 5126
            || pos["type"] != "VEC3"
            || prim["extensions"]
                .get("KHR_draco_mesh_compression")
                .is_some()
        {
            return Some("unsupported position data");
        }
        for attr in [
            "POSITION",
            "NORMAL",
            "TEXCOORD_0",
            "COLOR_0",
            "JOINTS_0",
            "WEIGHTS_0",
        ] {
            if let Some(index) = attrs.get(attr) {
                let data = accessor(index);
                if data.get("sparse").is_some() || data["count"] != pos["count"] {
                    return Some("sparse or incomplete vertex data");
                }
                if !embedded_view(doc, data) {
                    return Some("vertex data must use the GLB binary buffer");
                }
            }
        }
        if let Some(normal) = attrs.get("NORMAL").map(accessor) {
            if normal["type"] != "VEC3" || normal["componentType"] != 5126 {
                return Some("unsupported normal data");
            }
        }
        // The GLB reader decodes float UV0. Its zero-UV or untextured fallback
        // is useful for playback but would lose the selected surface's identity.
        if let Some(uv) = attrs.get("TEXCOORD_0").map(accessor) {
            if uv["componentType"] != 5126 || uv["type"] != "VEC2" {
                return Some("unsupported texture coordinate data");
            }
        }
        if let Some(material) = prim.get("material") {
            let mat = &doc["materials"][material.as_u64().unwrap_or(u64::MAX) as usize];
            if !mat.is_object() {
                return Some("missing source material");
            }
            let Some(tri) = triangles.get(expected) else {
                return Some("missing material geometry");
            };
            let pbr = &mat["pbrMetallicRoughness"];
            for (texture, loaded) in [
                (&pbr["baseColorTexture"], tri.texture_idx),
                (&pbr["metallicRoughnessTexture"], tri.mr_texture_idx),
                (&mat["emissiveTexture"], tri.emissive_texture_idx),
            ] {
                if texture.is_null() {
                    continue;
                }
                let Some(index) = texture["index"].as_u64() else {
                    return Some("missing texture index");
                };
                let map = &doc["textures"][index as usize];
                if let Some(i) = map["sampler"].as_u64() {
                    let sampler = &doc["samplers"][i as usize];
                    // glTF uses REPEAT (10497) when a wrap mode is omitted.
                    *non_repeat_wrap |= ["wrapS", "wrapT"]
                        .iter()
                        .any(|&k| sampler[k].as_u64().is_some_and(|wrap| wrap != 10497));
                }
                let image = map["source"].as_u64().map(|i| &doc["images"][i as usize]);
                if !image.is_some_and(|im| embedded_view(doc, im)) {
                    return Some("texture data must use the GLB binary buffer");
                }
                let transform = &texture["extensions"]["KHR_texture_transform"];
                if loaded.is_none()
                    || attrs.get("TEXCOORD_0").is_none()
                    || texture["texCoord"].as_u64().unwrap_or(0) != 0
                    || transform["texCoord"].as_u64().unwrap_or(0) != 0
                    || transform["rotation"].as_f64().unwrap_or(0.) != 0.
                {
                    return Some("missing texture or unsupported texture coordinates");
                }
                // sample_triangle_material computes a single UV from the base
                // texture transform, shared by all three material channels.
                if texture_pair(transform, "scale", Vec2::ONE) != Some(tri.uv_scale)
                    || texture_pair(transform, "offset", Vec2::ZERO) != Some(tri.uv_offset)
                {
                    return Some("unsupported per-map texture transforms");
                }
            }
        }
        let vertices = prim.get("indices").map(accessor).unwrap_or(pos);
        if !embedded_view(doc, vertices) {
            return Some("index data must use the GLB binary buffer");
        }
        let count = vertices["count"].as_u64().unwrap_or(0) as usize;
        if vertices.get("sparse").is_some() || count == 0 || !count.is_multiple_of(3) {
            return Some("missing, sparse or incomplete triangles");
        }
        expected += count / 3;
    }
    if expected != triangles.len() {
        return Some("not all source triangles survived mesh import");
    }
    if triangles.iter().any(|t| {
        t.provenance.is_none()
            || t.pos.iter().chain(&t.norm).any(|p| !p.is_finite())
            || t.uv.iter().any(|uv| !uv.is_finite())
    }) {
        return Some("missing provenance or non-finite geometry");
    }
    if !triangles.iter().any(|t| {
        let [a, b, c] = t.pos;
        (b - a).cross(c - a).length_squared() > 0.
    }) {
        return Some("mesh has zero surface area");
    }
    None
}

#[cfg(test)]
mod tests;
