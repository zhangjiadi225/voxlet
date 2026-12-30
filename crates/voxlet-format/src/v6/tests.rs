use super::*;
use crate::drivers::{
    DiscreteAppearanceTrack, RigDriverCombine, RigDriverInput, RigDriverSample,
    RigDriverSampleValue, RigDriverScope, RigDriverSpec, RigDriverTarget, RigExtensions,
    RigMaterialEntry, RigParamKind, RigParamSpec,
};
use crate::surfel::{SurfelMorphDelta, SurfelMorphTarget};
use crate::{
    BoneVisual, BundleMetadata, CameraPreset, EnvironmentSpec, MaterialPalette, RigBoneSpec,
    SurfelAsset, SurfelLodLevel, UnpackedSurfel,
};

mod live_layers;

fn base_bundle() -> VoxletWorldBundle {
    let pt = SurfelAsset::pack_point(
        [-1.0; 3],
        [1.0; 3],
        1.0,
        &UnpackedSurfel {
            pos: [0.0, 0.0, 0.0],
            radius: 0.25,
            rgb: [220, 190, 170],
            metallic: 0.0,
            normal: [0.0, -1.0, 0.0],
            roughness: 0.6,
            emissive: 0.0,
        },
    );
    VoxletWorldBundle {
        meta: BundleMetadata {
            id: "v6_test".into(),
            title: "v6 test".into(),
            author: "".into(),
            description: "".into(),
        },
        palette: MaterialPalette::default(),
        environment: EnvironmentSpec::default(),
        chunks: vec![],
        bricks: vec![],
        cards: vec![],
        placed_cards: vec![],
        rigs: vec![crate::RigTemplate {
            id: "rig0".into(),
            bones: vec![RigBoneSpec {
                id: "head".into(),
                parent_index: None,
                rest_offset: [0.0; 3],
                rest_rotation_quat: [0.0, 0.0, 0.0, 1.0],
                rest_scale: [1.0; 3],
                visual: BoneVisual::Empty,
            }],
            clips: vec![crate::MotionClip3D {
                id: "idle".into(),
                duration_ms: 1000,
                mode: crate::LoopMode::Loop,
                art_tick_hz: 0,
                tracks: vec![],
            }],
            walk_reference_speed: 1.0,
            sockets: vec![],
            extensions: None,
        }],
        splines: vec![],
        actors: vec![],
        director_cues: vec![],
        camera_presets: vec![CameraPreset::default()],
        scroll_tour: vec![],
        surfels: vec![SurfelAsset {
            id: "s0".into(),
            bounds_min: [-1.0; 3],
            bounds_max: [1.0; 3],
            radius_scale: 1.0,
            surface_area: 1.0,
            points: vec![pt].into(),
            skin: None,
            lod_levels: vec![SurfelLodLevel {
                count: 1,
                radius_multiplier: 1.0,
            }],
            outline_enabled: false,
            double_sided: false,
            unlit_shading: false,
            morph_table: None,
        }],
        surfel_bindings: vec![],
    }
}

fn pack_from(bundle: &VoxletWorldBundle) -> crate::VoxletAssetPack {
    crate::VoxletAssetPack {
        meta: crate::AssetPackMeta {
            id: "test".into(),
            name: "test".into(),
            version: "1".into(),
            author: "test".into(),
            license: String::new(),
            description: String::new(),
            tags: vec![],
        },
        palette: None,
        bricks: vec![],
        cards: bundle.cards.clone(),
        rigs: bundle.rigs.clone(),
        surfels: bundle.surfels.clone(),
        surfel_bindings: vec![],
    }
}

#[test]
fn core_scene_and_extensions_use_v6_and_roundtrip_driver_morph_and_appearance() {
    let limits = VoxletLimits::default();
    let plain = base_bundle();
    let plain_bytes = plain.encode_vxc().unwrap();
    assert_eq!(
        u16::from_le_bytes([plain_bytes[4], plain_bytes[5]]),
        VXC_SCHEMA_VERSION_V6
    );

    let mut ext_bundle = plain;
    ext_bundle.rigs[0].extensions = Some(RigExtensions {
        live_layers: None,
        params: vec![RigParamSpec {
            id: "blink".into(),
            kind: RigParamKind::Scalar,
            unit: "ratio".into(),
            default_value: 0.0,
            min: 0.0,
            max: 1.0,
            allow_action: true,
            allow_host: true,
        }],
        drivers: vec![RigDriverSpec {
            id: "d0".into(),
            scope: RigDriverScope::ActorShared,
            input: RigDriverInput::Param { param_index: 0 },
            target: RigDriverTarget::MorphWeight {
                surfel_index: 0,
                target_index: 0,
            },
            combine: RigDriverCombine::Exclusive,
            samples: vec![
                RigDriverSample {
                    input: 0.0,
                    value: RigDriverSampleValue::Scalar { value: 0.0 },
                },
                RigDriverSample {
                    input: 1.0,
                    value: RigDriverSampleValue::Scalar { value: 1.0 },
                },
            ],
        }],
        direction_variants: vec![],
        materials: vec![RigMaterialEntry {
            id: "glow".into(),
            rgb: [255, 220, 120],
            metallic: 0.0,
            roughness: 0.3,
            emissive: 0.8,
        }],
        clip_extensions: BTreeMap::from([(
            "idle".into(),
            ClipExtensions {
                param_tracks: vec![],
                morph_tracks: vec![],
                appearance_tracks: vec![DiscreteAppearanceTrack {
                    bone_id: "head".into(),
                    visibility_keys: vec![(0.0, true), (0.5, false)],
                    material_keys: vec![(0.0, 0)],
                }],
            },
        )]),
    });
    ext_bundle.surfels[0].morph_table = Some(SurfelMorphTable {
        targets: vec![SurfelMorphTarget {
            name: "blink".into(),
            max_displacement: 0.2,
            deltas: vec![SurfelMorphDelta {
                point_index: 0,
                pos_delta: [0.0, 0.0, -0.2],
                normal_delta: [0.0; 3],
                radius_delta: 0.0,
            }],
        }],
        max_influences_per_point: 4,
    });

    let encoded = ext_bundle.encode_vxc().unwrap();
    assert_eq!(
        u16::from_le_bytes([encoded[4], encoded[5]]),
        VXC_SCHEMA_VERSION_V6
    );
    assert!(VxcCoreArchive::open(&encoded, &limits).is_err());
    let (_, core, _) = split_v6(&encoded, &limits).unwrap();
    let entry = core
        .chunks()
        .iter()
        .find(|e| e.kind == VxcChunkKind::SurfelLodTier)
        .unwrap();
    let record = encoded[HEADER_SIZE..]
        .as_chunks::<ENTRY_SIZE>()
        .0
        .iter()
        .find(|r| r[0] == VxcChunkKind::SurfelLodTier as u8)
        .unwrap();
    assert_eq!(
        entry.offset,
        u64::from_le_bytes(record[12..20].try_into().unwrap())
    );
    let (world, cache) = decode_reusable(&encoded, &limits).unwrap();
    assert_eq!(encode_with_cache(&world, Some(&cache)).unwrap(), encoded);

    #[cfg(feature = "compact")]
    {
        let (_, packed) = repack_compact(&encoded, &limits).unwrap();
        let restored = decode(&packed, &limits).unwrap();
        assert_eq!(restored.encode_vxc().unwrap(), encoded);
    }

    let decoded = VoxletWorldBundle::decode_vxc(&encoded, &limits).unwrap();
    assert_eq!(decoded.rigs[0].extensions, ext_bundle.rigs[0].extensions);
    assert_eq!(
        decoded.surfels[0].morph_table,
        ext_bundle.surfels[0].morph_table
    );

    let pack = pack_from(&ext_bundle);
    let ext = pack.rigs[0].extensions.as_ref().unwrap();
    // Live layers belong in their own table, outside each rig record.
    let old = (
        &ext.params,
        &ext.drivers,
        &ext.direction_variants,
        &ext.materials,
        &ext.clip_extensions,
    );
    assert_eq!(
        bincode::serialize(ext).unwrap(),
        bincode::serialize(&old).unwrap()
    );
    let bytes = pack.encode_vxpack().unwrap();
    assert_eq!(bytes[4], 6);
    let mut old = bytes.clone();
    old[4] = 5;
    assert!(matches!(
        crate::VoxletAssetPack::decode_vxpack(&old, &limits),
        Err(FormatError::UnsupportedVersion(5))
    ));
    let copy = crate::VoxletAssetPack::decode_vxpack(&bytes, &limits).unwrap();
    assert_eq!(copy.rigs[0].extensions, pack.rigs[0].extensions);
    assert_eq!(copy.surfels[0].morph_table, pack.surfels[0].morph_table);
    let tiny = VoxletLimits {
        max_morph_total_deltas: 0,
        ..limits
    };
    assert!(crate::VoxletAssetPack::decode_vxpack(&bytes, &tiny).is_err());
    assert!(decode(&encoded, &tiny).is_err());
    let end = HEADER_SIZE
        + ENTRY_SIZE * (u32::from_le_bytes(encoded[8..12].try_into().unwrap()) as usize);
    for offset in [0, 4, 8, 12] {
        let mut bad = encoded.clone();
        let last = end - ENTRY_SIZE;
        match offset {
            0 => bad.copy_within(last - ENTRY_SIZE..last - ENTRY_SIZE + 12, last),
            12 => bad.copy_within(last - ENTRY_SIZE + 12..last - ENTRY_SIZE + 20, last + 12),
            _ => bad[last + offset] = 1,
        }
        let checksum = fnv1a_64(&bad[HEADER_SIZE..end]);
        bad[12..20].copy_from_slice(&checksum.to_le_bytes());
        assert!(decode(&bad, &limits).is_err(), "offset {offset}");
    }
    // Reject unknown capability bit.
    let mut bad = encoded.clone();
    bad[7] |= 0x80;
    assert!(decode(&bad, &limits).is_err());
}

#[test]
fn morph_table_rejects_duplicate_and_out_of_range_indices() {
    let limits = VoxletLimits::default();
    let bad_oob = SurfelMorphTable {
        targets: vec![SurfelMorphTarget {
            name: "oob".into(),
            max_displacement: 0.1,
            deltas: vec![SurfelMorphDelta {
                point_index: 5,
                pos_delta: [0.1, 0.0, 0.0],
                normal_delta: [0.0; 3],
                radius_delta: 0.0,
            }],
        }],
        max_influences_per_point: 4,
    };
    assert!(bad_oob.validate(1, &limits).is_err());

    let bad_dup = SurfelMorphTable {
        targets: vec![SurfelMorphTarget {
            name: "dup".into(),
            max_displacement: 0.1,
            deltas: vec![
                SurfelMorphDelta {
                    point_index: 0,
                    pos_delta: [0.1, 0.0, 0.0],
                    normal_delta: [0.0; 3],
                    radius_delta: 0.0,
                },
                SurfelMorphDelta {
                    point_index: 0,
                    pos_delta: [0.2, 0.0, 0.0],
                    normal_delta: [0.0; 3],
                    radius_delta: 0.0,
                },
            ],
        }],
        max_influences_per_point: 4,
    };
    assert!(bad_dup.validate(1, &limits).is_err());
}

#[test]
fn staging_roundtrips_separately_and_rejects_bad_links_keys_and_masks() {
    use crate::staging::{LightKey, Reveal, Staging, SurfaceKey, SurfaceTrack};
    let mut world = base_bundle();
    let core_environment = bincode::serialize(&world.environment).unwrap();
    world.actors.push(crate::SceneActorSpec {
        id: "actor".into(),
        role_tag: String::new(),
        rig_id: "rig0".into(),
        initial_position: [0.; 3],
        initial_yaw: 0.,
        scale: 1.,
        outline_group: 0,
        palette_remap: vec![],
        visual_overrides: vec![],
        surface_mode: crate::SurfaceMode::Free3D,
        behavior: crate::ActorBehavior::Stationary {
            clip_id: "idle".into(),
            phase_offset_ms: 0,
        },
    });
    world.surfel_bindings.push(crate::SurfelRigBinding {
        rig_id: "rig0".into(),
        surfel_id: "s0".into(),
        root_bone_id: None,
        inverse_bind_matrices: vec![],
    });
    let track = SurfaceTrack {
        actor: "actor".into(),
        part: Some("head".into()),
        param: None,
        trail: 0.2,
        reveal: Reveal::Path {
            points: vec![[0.; 3], [1.; 3]],
        },
        keys: vec![SurfaceKey {
            ms: 100,
            progress: 0.5,
            emission: 0.6,
            flow: 1.,
            glow: 0.3,
        }],
    };
    world.environment.staging = Some(Staging {
        duration_ms: 200,
        lighting: vec![LightKey {
            ms: 50,
            night: 0.7,
            intensity: 0.6,
        }],
        surfaces: vec![track.clone()],
        ..Default::default()
    });
    assert_eq!(
        bincode::serialize(&world.environment).unwrap(),
        core_environment
    );
    let mut bytes = encode(&world).unwrap();
    assert_eq!(bytes[6], CAP_STAGING as u8);
    let bounds = VoxletLimits::default();
    let recovered = decode(&bytes, &bounds).unwrap();
    assert_eq!(recovered.environment.staging, world.environment.staging);
    let (editable, cache) = decode_reusable(&bytes, &bounds).unwrap();
    assert_eq!(editable.environment.staging, world.environment.staging);
    assert_eq!(encode_with_cache(&editable, Some(&cache)).unwrap(), bytes);
    bytes[6] = 0;
    assert!(decode(&bytes, &bounds).is_err());
    for broken in [
        SurfaceTrack {
            part: Some("unknown".into()),
            ..track.clone()
        },
        SurfaceTrack {
            param: Some("unknown".into()),
            ..track.clone()
        },
        SurfaceTrack {
            keys: vec![track.keys[0]; 2],
            ..track.clone()
        },
        SurfaceTrack {
            reveal: Reveal::Path {
                points: vec![[0.; 3]; 2],
            },
            ..track.clone()
        },
        SurfaceTrack {
            reveal: Reveal::Mask {
                size: [2, 2],
                values: vec![0; 3],
            },
            ..track.clone()
        },
    ] {
        world.environment.staging.as_mut().unwrap().surfaces = vec![broken];
        assert!(encode(&world).is_err());
    }
    world.environment.staging.as_mut().unwrap().surfaces = vec![track.clone(), track];
    assert!(encode(&world).is_err());
}
