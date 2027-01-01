//! Lossless editable-subset classifier for imported GLB/VRM models (H4).
//!
//! Only accepts models whose bindings can be represented losslessly as either:
//! 1. Rigid single-bone ownership (`max_weight >= 0.999`), or
//! 2. Verified two-bone parent-child smoothstep blends matching `JointBinding::Blend`.
//!
//! Multi-weight skinning (>2 influences or non-parent-child pairs), morph-weight
//! channels, or non-uniform/non-identity rest transforms are returned as
//! `PlaybackOnly` with explicit reasons — never silently downgraded to rigid.
//! `AuthoringMesh::static_parts` is an explicit, separate default-pose copy.
mod static_parts;
pub(super) mod static_pose;

use super::types::{GlbAnimInterpolation, LoadedAnimatedGlb, ModelProvenance, TriangleProvenance};
use super::MIN_SURFEL_TARGET;
use crate::entity::{
    Action, Document, JointTrack, Part, Representation, TrsKey, AUTHORING_VERSION,
};
use crate::pack::CompileError;
use crate::pipelines::surface::{
    JointBinding, Material, Node, OrientedPoint, Patch, Shape, SurfaceModel,
};
use glam::{Quat, Vec3};
use serde::{Deserialize, Serialize};
pub use static_parts::{StaticInventory, StaticNode, StaticPart};
use std::collections::{BTreeMap, BTreeSet};
use voxlet_format::{fnv1a_64, LoopMode, RigTemplate, SurfelAsset};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum EditableRejectionReason {
    MissingJoints,
    MultiWeightInfluence {
        tri_idx: usize,
        count: usize,
    },
    NonParentChildBlend {
        tri_idx: usize,
        joint_a: usize,
        joint_b: usize,
    },
    NonIdentityRestRotation {
        joint: String,
    },
    NonUniformOrNegativeRestScale {
        joint: String,
    },
    UnsupportedAnimationChannels {
        channels: Vec<String>,
    },
    NoTriangles,
    InexactBinding {
        joint: String,
    },
    Unrepresentable {
        reason: String,
    },
}

#[derive(Debug, Clone)]
pub enum EditableImportClassification {
    Editable {
        document: Box<Document>,
        provenance: ModelProvenance,
    },
    PlaybackOnly {
        reasons: Vec<EditableRejectionReason>,
    },
}

// Keep the authoring inventory and material table out of public playback types.
// A sampled color cannot identify a material, especially on a textured surface.
#[derive(Default)]
pub(super) struct AuthoringMetadata {
    indices: BTreeMap<(usize, usize), usize>,
    names: BTreeMap<usize, String>,
    pub(super) inventory: StaticInventory,
    selected_nodes: BTreeSet<usize>,
}

impl AuthoringMetadata {
    pub(super) fn record(
        &mut self,
        mesh: usize,
        primitive: usize,
        index: usize,
        name: Option<&str>,
    ) {
        self.indices.insert((mesh, primitive), index);
        self.names.entry(index).or_insert_with(|| {
            // glTF names are optional, need not be unique and may contain path separators.
            let mut id = format!("material_{index}");
            if let Some(name) = name.filter(|n| !n.trim().is_empty()) {
                id.push('.');
                id.push_str(&name.replace(['/', '\\', ':', '\0'], "_"));
            }
            id
        });
    }

    fn patch(&self, tri: &TriangleProvenance) -> &str {
        self.indices
            .get(&(tri.mesh_idx, tri.primitive_idx))
            .map_or("surface", |i| self.names[i].as_str())
    }
}

/// Import from original bytes when editable patches should retain material identities.
/// The ordinary playback loaders and programmatically assembled meshes stay unchanged.
pub struct AuthoringMesh {
    glb: LoadedAnimatedGlb,
    metadata: AuthoringMetadata,
}

impl AuthoringMesh {
    pub fn from_bytes(bytes: &[u8], label: &str) -> Result<Self, CompileError> {
        let mut metadata = AuthoringMetadata::default();
        let glb = super::glb::parse_animated_glb(bytes, label, Some(&mut metadata))?;
        Ok(Self { glb, metadata })
    }

    pub fn from_file(path: &std::path::Path) -> Result<Self, CompileError> {
        let mut metadata = AuthoringMetadata::default();
        let glb = super::glb::parse_animated_file(path, Some(&mut metadata))?;
        Ok(Self { glb, metadata })
    }

    pub fn classify(
        &self,
        id: &str,
        spacing: f32,
        resolution: u16,
        max_surfels: Option<usize>,
    ) -> EditableImportClassification {
        classify(
            id,
            &self.glb,
            spacing,
            resolution,
            max_surfels,
            &self.metadata,
        )
    }
}

/// Convenience import at the same default resolution as bake-mesh.
pub fn classify_editable_glb(
    id: &str,
    glb: &LoadedAnimatedGlb,
    spacing: f32,
) -> EditableImportClassification {
    classify_editable_glb_at(id, glb, spacing, 128, None)
}

pub fn classify_editable_glb_at(
    id: &str,
    glb: &LoadedAnimatedGlb,
    spacing: f32,
    resolution: u16,
    max_surfels: Option<usize>,
) -> EditableImportClassification {
    classify(
        id,
        glb,
        spacing,
        resolution,
        max_surfels,
        &AuthoringMetadata::default(),
    )
}

fn classify(
    id: &str,
    glb: &LoadedAnimatedGlb,
    spacing: f32,
    resolution: u16,
    max_surfels: Option<usize>,
    metadata: &AuthoringMetadata,
) -> EditableImportClassification {
    match import(id, glb, spacing, resolution, max_surfels, metadata) {
        Ok(document) => EditableImportClassification::Editable {
            provenance: document
                .model_provenance
                .clone()
                .expect("import records its source"),
            document: Box::new(document),
        },
        Err(reason) => EditableImportClassification::PlaybackOnly {
            reasons: vec![reason],
        },
    }
}

fn unsupported(reason: impl Into<String>) -> EditableRejectionReason {
    EditableRejectionReason::Unrepresentable {
        reason: reason.into(),
    }
}

fn import(
    id: &str,
    glb: &LoadedAnimatedGlb,
    spacing: f32,
    resolution: u16,
    max_surfels: Option<usize>,
    metadata: &AuthoringMetadata,
) -> Result<Document, EditableRejectionReason> {
    use EditableRejectionReason::*;
    if !metadata.selected_nodes.is_empty() && max_surfels.is_some_and(|n| n < MIN_SURFEL_TARGET) {
        return Err(unsupported(format!(
            "static parts require a sampling budget of at least {MIN_SURFEL_TARGET}",
        )));
    }
    if glb.joints.is_empty() {
        return Err(MissingJoints);
    }
    if glb.skinned_tris.is_empty() {
        return Err(NoTriangles);
    }
    if !glb.unsupported_channels.is_empty() {
        return Err(UnsupportedAnimationChannels {
            channels: glb.unsupported_channels.clone(),
        });
    }
    for anim in &glb.animations {
        if anim
            .channels
            .iter()
            .any(|ch| ch.interpolation != GlbAnimInterpolation::Linear)
        {
            return Err(unsupported(format!(
                "{}: editable TRS requires linear channels",
                anim.name
            )));
        }
    }
    for (i, j) in glb.joints.iter().enumerate() {
        if j.parent_joint_idx.is_some_and(|parent| parent >= i) {
            return Err(unsupported("invalid joint hierarchy"));
        }
        let q = Quat::from_array(j.rest_rotation).normalize();
        if !q.is_finite() || q.xyz().length() > 1e-6 {
            return Err(NonIdentityRestRotation {
                joint: j.name.clone(),
            });
        }
        if !Vec3::from(j.rest_scale).abs_diff_eq(Vec3::ONE, 1e-6) {
            return Err(NonUniformOrNegativeRestScale {
                joint: j.name.clone(),
            });
        }
    }
    // Validate all input influences before the normal renderer can prune or
    // quantize them. The bind proof below is on the actual ordered samples.
    let mut topology = Vec::new();
    for (ti, st) in glb.skinned_tris.iter().enumerate() {
        let mut active = BTreeSet::new();
        for (joints, weights) in st.joints.iter().zip(st.weights) {
            if (weights.iter().sum::<f32>() - 1.).abs() > 1e-5
                || weights.iter().any(|w| !w.is_finite() || *w < 0.)
            {
                return Err(unsupported("invalid input weights"));
            }
            for (&joint, weight) in joints.iter().zip(weights) {
                if weight == 0. {
                    continue;
                }
                let joint = joint as usize;
                if joint >= glb.joints.len() {
                    return Err(unsupported("joint index out of bounds"));
                }
                active.insert(joint);
            }
        }
        if active.len() > 2 {
            return Err(MultiWeightInfluence {
                tri_idx: ti,
                count: active.len(),
            });
        }
        if active.len() == 2 {
            let (a, b) = (*active.first().unwrap(), *active.last().unwrap());
            if glb.joints[b].parent_joint_idx != Some(a) {
                return Err(NonParentChildBlend {
                    tri_idx: ti,
                    joint_a: a,
                    joint_b: b,
                });
            }
        }
        serde_json::to_writer(&mut topology, &(st.tri.provenance, st.joints, st.weights))
            .map_err(|e| unsupported(e.to_string()))?;
        if st.tri.provenance.is_none() {
            for v in st.tri.pos {
                for x in v.to_array() {
                    topology.extend(x.to_le_bytes());
                }
            }
        }
    }
    let mut provenance = ModelProvenance {
        source_content_id: glb.source_content_id.clone(),
        units_scale: 1.,
        origin_offset: [0.; 3],
        coord_transform: "gltf_yup_to_voxlet_zup_rot_x_90".into(),
        topology_fingerprint: format!("{:016x}", fnv1a_64(&topology)),
        joint_names: vec![],
        joint_parents: glb.joints.iter().map(|j| j.parent_joint_idx).collect(),
        samples: vec![],
    };
    let (asset, _, rig, report) = super::surfel::bake_with_sources(
        glb,
        id,
        resolution,
        max_surfels,
        false,
        Some(&mut provenance),
        Some(&metadata.selected_nodes),
    );
    let mut tags = vec!["imported-glb".into()];
    if !metadata.selected_nodes.is_empty() {
        // Sampling, transparency or occlusion can remove just one instance of a
        // grouped part. Never deliver a partially selected copy as editable.
        let mut missing = metadata.selected_nodes.clone();
        for sample in &provenance.samples {
            missing.remove(&sample.tri.node_idx);
        }
        if !missing.is_empty() {
            return Err(unsupported(format!(
                "static nodes without sampled points: {missing:?}"
            )));
        }
        tags.push("static-parts".into());
    }
    if asset.points.is_empty() {
        return Err(NoTriangles);
    }
    if report
        .anim_report
        .as_ref()
        .is_some_and(|r| r.clips.iter().any(|c| !c.within_tolerance))
    {
        return Err(unsupported(
            "animation exceeds sampling tolerance or duration precision",
        ));
    }
    let mut nodes = BTreeMap::new();
    let mut parts = BTreeMap::new();
    let mut origins = vec![Vec3::ZERO; rig.bones.len()];
    let mut blends = vec![vec![]; rig.bones.len()];
    let mut ids = BTreeSet::new();
    for (i, bone) in rig.bones.iter().enumerate() {
        let mut name = bone.id.clone();
        if crate::media::storage::check_id(&name).is_err() || ids.contains(&name) {
            name = format!("joint_{i}");
            while ids.contains(&name) {
                name.push('_');
            }
        }
        ids.insert(name.clone());
        let parent = glb.joints[i].parent_joint_idx;
        origins[i] = Vec3::from(bone.rest_offset) + parent.map_or(Vec3::ZERO, |p| origins[p]);
        let role = bone.id.clone();
        parts.insert(
            name.clone(),
            Part {
                role,
                parent: parent.map(|p| provenance.joint_names[p].clone()),
                side: None,
                tags: vec![],
                locked: Default::default(),
                limits_deg: None,
            },
        );
        nodes.insert(
            name.clone(),
            Node {
                offset: bone.rest_offset,
                axis: None,
                binding: JointBinding::Rigid,
                anchors: BTreeMap::new(),
                patches: BTreeMap::new(),
            },
        );
        provenance.joint_names.push(name);
    }

    for (&word, sample) in asset.points.iter().zip(&provenance.samples) {
        let point = asset.unpack_point(word);
        // Topological order means the later joint of a validated pair is the child.
        let joint = sample
            .joints
            .iter()
            .copied()
            .zip(sample.weights)
            .filter_map(|(j, w)| (w > 0.).then_some(j as usize))
            .max()
            .ok_or_else(|| unsupported("empty binding"))?;
        let weight: f32 = sample
            .joints
            .iter()
            .zip(sample.weights)
            .filter_map(|(&j, w)| (j as usize == joint).then_some(w))
            .sum();
        let local = Vec3::from(point.pos) - origins[joint];
        blends[joint].push((local, weight));
        let node = nodes.get_mut(&provenance.joint_names[joint]).unwrap();
        let material = Material {
            rgb: point.rgb,
            roughness: point.roughness,
            metallic: point.metallic,
            emissive: point.emissive,
        };
        let patch = node
            .patches
            .entry(metadata.patch(&sample.tri).into())
            .or_insert_with(|| Patch {
                center: [0.; 3],
                rotation_deg: [0.; 3],
                material,
                spacing: None,
                strokes: vec![],
                shape: Shape::Points {
                    points: BTreeMap::new(),
                },
            });
        if let Shape::Points { points } = &mut patch.shape {
            if points
                .insert(
                    sample.point_id(),
                    OrientedPoint {
                        pos: local.to_array(),
                        normal: point.normal,
                        radius: point.radius,
                        material: Some(material),
                    },
                )
                .is_some()
            {
                return Err(unsupported("ambiguous sampled point identity"));
            }
        }
    }
    for (joint, points) in blends.iter().enumerate() {
        if points.iter().any(|(_, w)| *w < 1. - 1e-6) {
            let name = &provenance.joint_names[joint];
            nodes.get_mut(name).unwrap().binding =
                exact_blend(points).ok_or_else(|| InexactBinding {
                    joint: name.clone(),
                })?;
        }
    }
    let document = Document {
        schema_version: AUTHORING_VERSION,
        entity_id: id.into(),
        display_name: id.into(),
        license: String::new(),
        tags,
        parts,
        actions: actions(&rig, &provenance.joint_names)?,
        action_provenance: BTreeMap::new(),
        model_provenance: Some(provenance),
        sockets: BTreeMap::new(),
        params: BTreeMap::new(),
        drivers: BTreeMap::new(),
        direction_variants: BTreeMap::new(),
        representations: BTreeMap::from([(
            "solid".into(),
            Representation::Surface(SurfaceModel {
                spacing,
                nodes,
                double_sided: asset.double_sided,
                morph_targets: BTreeMap::new(),
                materials: BTreeMap::new(),
            }),
        )]),
    };
    document.encode("solid").map_err(unsupported)?;
    Ok(document)
}

// Solve smoothstep(dot(point-start,span)/|span|²) == child weight. Only a
// segment reproducing every quantized influence is representable by this rig.
fn exact_blend(points: &[(Vec3, f32)]) -> Option<JointBinding> {
    let inverse = |w: f32| 0.5 - ((1. - 2. * w).asin() / 3.).sin();
    let &(base, weight) = points.iter().find(|(_, w)| *w > 0. && *w < 1.)?;
    let intercept = inverse(weight);
    let mut basis = Vec::<Vec3>::new();
    let mut gradient = Vec3::ZERO;
    for &(pos, w) in points {
        if w <= 0. || w >= 1. {
            continue;
        }
        let delta = pos - base;
        let mut axis = delta;
        for &b in &basis {
            axis -= b * axis.dot(b);
        }
        if axis.length_squared() < 1e-8 {
            continue;
        }
        let residual = inverse(w) - intercept - gradient.dot(delta);
        gradient += axis * (residual / axis.length_squared());
        basis.push(axis.normalize());
        if basis.len() == 3 {
            break;
        }
    }
    if gradient.length_squared() < 1e-12 {
        gradient = match basis.as_slice() {
            [] => Vec3::X,
            [a] => a.any_orthonormal_vector(),
            [a, b] => a.cross(*b).normalize(),
            _ => return None,
        };
    }
    let span = gradient / gradient.length_squared();
    let start = base - span * intercept;
    let end = start + span;
    let span = end - start;
    let mut mixed = false;
    for &(pos, w) in points {
        let t = ((pos - start).dot(span) / span.length_squared()).clamp(0., 1.);
        let fitted = t * t * (3. - 2. * t);
        let packed = |value| SurfelAsset::quantize_weights_u8([1. - value, value, 0., 0.])[1];
        if !fitted.is_finite() || packed(fitted) != packed(w) {
            return None;
        }
        mixed |= (1..=254).contains(&packed(fitted));
    }
    mixed.then_some(JointBinding::Blend {
        start: start.to_array(),
        end: end.to_array(),
    })
}

fn actions(
    rig: &RigTemplate,
    names: &[String],
) -> Result<BTreeMap<String, Action>, EditableRejectionReason> {
    let mut actions = BTreeMap::new();
    for clip in &rig.clips {
        let mut tracks = BTreeMap::new();
        for track in &clip.tracks {
            let joint = rig
                .bones
                .iter()
                .position(|b| b.id == track.bone_id)
                .ok_or_else(|| unsupported("unknown bone"))?;
            let mut keys = vec![];
            for key in &track.keyframes {
                let ms = key.t * clip.duration_ms as f32;
                if (ms - ms.round()).abs() > 0.001 {
                    return Err(unsupported(format!(
                        "{}: sub-millisecond key",
                        track.bone_id
                    )));
                }
                keys.push(TrsKey {
                    ms: ms.round() as u32,
                    translation: key.translation,
                    rotation_quat: key.rotation_quat,
                    scale: key.scale,
                    path: None,
                    ease: None,
                });
            }
            tracks.insert(names[joint].clone(), JointTrack::Trs { keys });
        }
        let action = Action {
            beats_ms: vec![0, clip.duration_ms],
            looped: clip.mode == LoopMode::Loop,
            representation_tracks: BTreeMap::from([("solid".into(), tracks)]),
            ..Default::default()
        };
        if actions.insert(clip.id.clone(), action).is_some() {
            return Err(unsupported("duplicate clip ID"));
        }
    }
    Ok(actions)
}

#[cfg(test)]
mod tests;
