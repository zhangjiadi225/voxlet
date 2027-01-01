use super::{finite, positive, shapes, PartMap, Shape, SurfaceModel};
use crate::entity::{Document, JointTrack, PartReuse, REST};
use crate::pipelines::mesh::pack_oriented;
use glam::{Quat, Vec3};
use std::collections::BTreeMap;
use voxlet_format::{
    ActorBehavior, BoneKeyframe, BoneTrack, BoneVisual, BundleMetadata, CameraPreset, EasingKind,
    EnvironmentSpec, LoopMode, MaterialPalette, MotionClip3D, PointLightSpec, RigBoneSpec,
    RigTemplate, SceneActorSpec, SurfaceMode, SurfelRigBinding, VoxletLimits, VoxletWorldBundle,
};

impl SurfaceModel {
    pub(crate) fn clips(
        &self,
        doc: &Document,
        rep: &str,
        extensions: &mut Option<voxlet_format::RigExtensions>,
        mut retained: impl FnMut(&str) -> Option<MotionClip3D>,
    ) -> Result<Vec<MotionClip3D>, String> {
        let mut clips = vec![MotionClip3D {
            id: REST.into(),
            duration_ms: 1000,
            mode: LoopMode::Hold,
            art_tick_hz: 0,
            tracks: Vec::new(),
        }];
        for (id, action) in &doc.actions {
            if let Some(clip) = retained(id) {
                clips.push(clip);
                continue;
            }
            let mut tracks = Vec::new();
            for (bone, angles) in &action.angles_deg {
                let axis = self.nodes[bone]
                    .axis()
                    .map_err(|e| format!("{id}/{bone}: {e}"))?;
                if angles.windows(2).any(|a| (a[1] - a[0]).abs() > 180.) {
                    return Err(format!("{id}/{bone}: subdivide rotations over 180 degrees"));
                }
                let keyframes = action
                    .beats_ms
                    .iter()
                    .zip(angles)
                    .map(|(&time, degrees)| BoneKeyframe {
                        t: (f64::from(time) / f64::from(action.duration_ms())) as f32,
                        rotation_quat: Quat::from_axis_angle(axis, degrees.to_radians()).to_array(),
                        easing: EasingKind::Linear,
                        ..Default::default()
                    })
                    .collect();
                tracks.push(BoneTrack {
                    bone_id: bone.clone(),
                    keyframes,
                });
            }
            for (bone, track) in action.independent(rep) {
                let time = |ms| crate::entity::tracks::normalized(ms, action.duration_ms());
                let mut keyframes = Vec::new();
                let baked = track.baked()?;
                match baked.as_ref().unwrap_or(track) {
                    JointTrack::Angle { keys } => {
                        let axis = self.nodes[bone].axis()?;
                        let pose = |t, deg: f32| BoneKeyframe {
                            t,
                            rotation_quat: Quat::from_axis_angle(axis, deg.to_radians()).to_array(),
                            easing: EasingKind::Linear,
                            ..Default::default()
                        };
                        for (i, k) in keys.iter().enumerate() {
                            if i > 0
                                && crate::entity::tracks::needs_midpoint(keys[i - 1].deg - k.deg)
                            {
                                let prev = keys[i - 1];
                                keyframes.push(pose(
                                    (time(prev.ms) + time(k.ms)) * 0.5,
                                    (prev.deg + k.deg) * 0.5,
                                ));
                            }
                            keyframes.push(pose(time(k.ms), k.deg));
                        }
                    }
                    JointTrack::Trs { keys } => {
                        let mut previous: Option<Quat> = None;
                        for k in keys {
                            let mut q = Quat::from_array(k.rotation_quat).normalize();
                            if previous.is_some_and(|p| p.dot(q) < 0.) {
                                q = -q;
                            }
                            previous = Some(q);
                            keyframes.push(BoneKeyframe {
                                t: time(k.ms),
                                translation: k.translation,
                                rotation_quat: q.to_array(),
                                scale: k.scale,
                                easing: EasingKind::Linear,
                                ..Default::default()
                            });
                        }
                    }
                }
                tracks.push(BoneTrack {
                    bone_id: bone.clone(),
                    keyframes,
                });
            }
            if let Some(links) = action.motion_links.get(rep) {
                let params = action
                    .bake_links(doc, rep, links, &mut tracks)
                    .map_err(|e| format!("{id}/{rep}: {e}"))?;
                if !params.is_empty() {
                    extensions
                        .as_mut()
                        .ok_or("motion links need rig parameters")?
                        .clip_extensions
                        .entry(id.clone())
                        .or_default()
                        .param_tracks
                        .extend(params);
                }
            }
            tracks.sort_by(|a, b| a.bone_id.cmp(&b.bone_id));
            clips.push(MotionClip3D {
                id: id.clone(),
                duration_ms: action.duration_ms(),
                mode: action.mode(),
                art_tick_hz: 0,
                tracks,
            });
        }
        Ok(clips)
    }

    pub(crate) fn compile(
        &self,
        doc: &Document,
        rep: &str,
        id: &str,
        reuse: Option<&PartReuse<'_>>,
    ) -> Result<(VoxletWorldBundle, BTreeMap<String, PartMap>), String> {
        positive(self.spacing)?;
        if self.nodes.keys().ne(doc.parts.keys()) {
            return Err("surface requires one node per part".into());
        }
        let inactive = doc.inactive_parts(&Default::default())?;
        let rig_id = format!("{id}.rig");
        let mut bones = Vec::new();
        let mut indices = BTreeMap::new();
        let mut parts = BTreeMap::<String, PartMap>::new();
        let mut surfels = Vec::new();
        let mut bindings = Vec::new();
        let mut surfel_indices = BTreeMap::<&str, u16>::new();
        let mut morph_target_indices = BTreeMap::<(String, String), u16>::new();
        let limits = VoxletLimits::default();
        let mut remaining = limits.max_surfel_points_per_frame;
        let mut min = Vec3::splat(f32::INFINITY);
        let mut max = Vec3::splat(f32::NEG_INFINITY);
        for part in doc.part_order()? {
            let node = &self.nodes[part];
            let parent = doc.parts[part].parent.as_deref();
            let origin = Vec3::from(node.offset)
                + parent.map_or(Vec3::ZERO, |p| Vec3::from(parts[p].rest_origin));
            finite(origin.to_array())?;
            indices.insert(part, bones.len() as u16);
            bones.push(RigBoneSpec {
                id: part.into(),
                parent_index: parent.map(|p| indices[p]),
                rest_offset: node.offset,
                rest_rotation_quat: Quat::IDENTITY.to_array(),
                rest_scale: [1.; 3],
                visual: BoneVisual::Empty,
            });
            let (mut map, draw) =
                if let Some(cached) = reuse.map(|c| c.get(part)).transpose()?.flatten() {
                    cached
                } else {
                    node.validate().map_err(|e| format!("{part}: {e}"))?;
                    let mut map = PartMap {
                        surfel_id: None,
                        patches: node.patches.keys().cloned().collect(),
                        points: vec![],
                        point_ids: node
                            .patches
                            .iter()
                            .filter_map(|(name, p)| {
                                let Shape::Points { points } = &p.shape else {
                                    return None;
                                };
                                Some((name.clone(), points.keys().cloned().collect()))
                            })
                            .collect(),
                        anchors: node.anchors.clone(),
                        rest_origin: origin.to_array(),
                    };
                    let mut samples = node
                        .sample(
                            self.spacing,
                            [0.5; 2],
                            // Reserve raw samples against the part limit. Erased samples and
                            // inactive parts never spend the per-frame draw budget below.
                            limits.max_surfel_points_per_asset,
                        )
                        .map_err(|e| format!("{part}: {e}"))?;
                    if !inactive.contains(part) && samples.points.len() > remaining {
                        return Err("particle frame budget exceeded".into());
                    }
                    let skin = node
                        .binding
                        .skin(&bones, indices[part], &samples.points)
                        .map_err(|e| format!("{part}: {e}"))?;
                    let draw = if !samples.points.is_empty() && !inactive.contains(part) {
                        samples.rank_tiers()?;

                        let sid = format!("{id}.{part}");
                        let (mut asset, order) = pack_oriented(
                            sid.clone(),
                            &samples.points,
                            &samples.ranks,
                            self.spacing,
                            samples.area,
                            self.double_sided,
                            skin.as_ref(),
                        );
                        map.points = order.into_iter().map(|i| samples.refs[i]).collect();
                        map.surfel_id = Some(sid.clone());
                        let (morph_table, _morph_reports) =
                            shapes::compile_part_morph_table(self, part, &map, &asset)?;
                        asset.morph_table = morph_table;
                        let binding = SurfelRigBinding {
                            rig_id: rig_id.clone(),
                            surfel_id: sid,
                            root_bone_id: skin.is_none().then(|| part.to_owned()),
                            inverse_bind_matrices: skin
                                .map(|s| s.inverse_bind.iter().map(|m| m.to_cols_array()).collect())
                                .unwrap_or_default(),
                        };
                        Some((asset, binding))
                    } else {
                        None
                    };
                    (map, draw)
                };
            map.rest_origin = origin.to_array();
            if let Some((asset, mut binding)) = draw {
                if asset.is_skinned() {
                    // A skin's joint palette is independent of which part owns its appearance.
                    binding.root_bone_id = doc
                        .actions
                        .values()
                        .any(|a| {
                            a.appearance_tracks
                                .get(rep)
                                .is_some_and(|t| t.contains_key(part))
                        })
                        .then(|| part.to_owned());
                }
                remaining = remaining
                    .checked_sub(asset.point_count())
                    .ok_or("particle frame budget exceeded")?;
                min = min
                    .min(origin + Vec3::from(asset.bounds_min) - Vec3::splat(asset.radius_scale));
                max = max
                    .max(origin + Vec3::from(asset.bounds_max) + Vec3::splat(asset.radius_scale));
                let s_idx = surfels.len() as u16;
                surfel_indices.insert(part, s_idx);
                if let Some(table) = &asset.morph_table {
                    for (t_idx, target) in table.targets.iter().enumerate() {
                        morph_target_indices
                            .insert((part.to_owned(), target.name.clone()), t_idx as u16);
                    }
                }
                surfels.push(asset);
                bindings.push(binding);
            }
            parts.insert(part.to_owned(), map);
        }
        if surfels.is_empty() {
            return Err("surface has no oriented points".into());
        }
        let extent = positive((max - min).length())?;
        let target = finite(((min + max) * 0.5).to_array())?;
        let mut extensions =
            doc.compile_rig_extensions(rep, &indices, &surfel_indices, &morph_target_indices)?;
        let rig = RigTemplate {
            id: rig_id.clone(),
            walk_reference_speed: 1.,
            bones,
            clips: self.clips(doc, rep, &mut extensions, |_| None)?,
            sockets: vec![],
            extensions,
        };
        let actor = SceneActorSpec {
            id: doc.entity_id.clone(),
            role_tag: "entity".into(),
            rig_id,
            initial_position: [0.; 3],
            initial_yaw: 0.,
            scale: 1.,
            surface_mode: SurfaceMode::Free3D,
            outline_group: 0,
            palette_remap: vec![],
            visual_overrides: vec![],
            behavior: ActorBehavior::Stationary {
                clip_id: REST.into(),
                phase_offset_ms: 0,
            },
        };
        Ok((
            VoxletWorldBundle {
                meta: BundleMetadata {
                    id: id.into(),
                    title: String::new(),
                    author: String::new(),
                    description: "Oriented surface particles".into(),
                },
                palette: MaterialPalette::default(),
                environment: EnvironmentSpec {
                    world_min: (min.min(Vec3::ZERO) - Vec3::splat(extent)).to_array(),
                    world_max: (max.max(Vec3::ZERO) + Vec3::splat(extent)).to_array(),
                    base_ground_z: min.z,
                    lights: vec![PointLightSpec {
                        position: (target + Vec3::new(-0.5, -0.8, 0.7) * extent).to_array(),
                        color_rgb: [1., 0.96, 0.9],
                        radius: extent * 2.4,
                        intensity: 1.4,
                        flicker_phase: 0.,
                    }],
                    ..Default::default()
                },
                chunks: vec![],
                bricks: vec![],
                cards: vec![],
                placed_cards: vec![],
                rigs: vec![rig],
                splines: vec![],
                actors: vec![actor],
                director_cues: vec![],
                camera_presets: vec![CameraPreset {
                    id: "overview".into(),
                    name: "Overview".into(),
                    target: target.to_array(),
                    yaw_rad: 0.32,
                    pitch_rad: 0.16,
                    ortho_height_voxels: extent * 1.12,
                }],
                scroll_tour: vec![],
                surfels,
                surfel_bindings: bindings,
            },
            parts,
        ))
    }
}
