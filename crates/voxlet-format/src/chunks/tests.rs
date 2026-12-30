use super::*;
use crate::*;

fn world() -> VoxletWorldBundle {
    VoxletWorldBundle {
        meta: BundleMetadata {
            id: "test".into(),
            title: String::new(),
            author: String::new(),
            description: String::new(),
        },
        palette: MaterialPalette::default(),
        environment: EnvironmentSpec::default(),
        chunks: vec![],
        bricks: vec![],
        cards: vec![],
        placed_cards: vec![],
        rigs: vec![],
        splines: vec![],
        actors: vec![],
        director_cues: vec![],
        camera_presets: vec![],
        scroll_tour: vec![],
        surfels: vec![],
        surfel_bindings: vec![],
    }
}

fn noise(i: u32) -> u32 {
    let v = (i ^ (i >> 16)).wrapping_mul(0x45d9f3b);
    let v = (v ^ (v >> 16)).wrapping_mul(0x45d9f3b);
    v ^ (v >> 16)
}

fn moving(w: u16, h: u16, count: usize) -> PixelCardAsset {
    let n = w as usize * h as usize;
    let mut prev = vec![0; n];
    let mut deltas = Vec::new();
    for t in 0..count {
        let mut plane: Vec<_> = (0..n).map(|i| noise((i + t) as u32) as u8).collect();
        if t % 3 == 0 {
            plane[n / 2] ^= 31;
        }
        deltas.push(plane.iter().zip(&prev).map(|(a, b)| a ^ b).collect());
        prev = plane;
    }
    PixelCardAsset {
        id: "card".into(),
        width: w,
        height: h,
        pivot_uv: [0., 0.],
        facing: CardFacing::FixedPlane,
        frames: vec![],
        rgba_frames: vec![],
        card_palette: (0..=255).map(|i| [i, 255 - i, i, 255]).collect(),
        indexed_delta_frames: deltas,
    }
}

fn shell(n: usize, extended: bool) -> SurfelAsset {
    let mut skin = SurfelSkinStream {
        joint_palette: (0..if extended { 512 } else { 256 }).collect(),
        influences: vec![],
        extended_joints: vec![],
        bone_weighted_centroids: vec![],
        bone_local_bounds: vec![],
    };
    let mut points = Vec::new();
    for i in 0..n {
        let v = noise(i as u32);
        let base = (i as u32 / 64 * 97) & 0xff00;
        let x = base + (v & 63);
        let y = base + ((v >> 8) & 63);
        let z = base + ((v >> 16) & 31);
        points.push([x | y << 16, z | 520 << 16, 0x0080_8050, 0x00ff_0211]);
        let j = (v >> 24) as u8;
        let (js, ws) = match i % 4 {
            0 => ([j, 0, 0, 0], [255, 0, 0, 0]),
            1 => ([j, 5, 0, 0], [j, 255 - j, 0, 0]),
            2 => ([j, 1, 3, 9], [32, 50, 100, 73]),
            _ => ([j, 2, 7, 8], [171, 0, 1, 5]),
        };
        let word = if extended {
            skin.extended_joints
                .push([256 + j as u16, js[1] as u16, js[2] as u16, js[3] as u16]);
            if i % 7 == 0 {
                v
            } else {
                0
            }
        } else {
            u32::from_le_bytes(js)
        };
        skin.influences.push([word, u32::from_le_bytes(ws)]);
    }
    // Widths 16, 15 and 0 occur in the same block.
    points[0][0] = 0;
    points[1][0] = 0x7fff_ffff;
    SurfelAsset {
        id: "surface".into(),
        bounds_min: [0.; 3],
        bounds_max: [1.; 3],
        radius_scale: 1.,
        surface_area: 1.,
        points: points.into(),
        skin: Some(skin),
        lod_levels: vec![
            SurfelLodLevel {
                count: 65,
                radius_multiplier: 2.,
            },
            SurfelLodLevel {
                count: (n - 7) as u32,
                radius_multiplier: 1.1,
            },
        ],
        outline_enabled: true,
        double_sided: true,
        unlit_shading: true,
        morph_table: None,
    }
}

fn rig() -> RigTemplate {
    let keys: Vec<_> = (0..128)
        .map(|i| {
            let t = i as f32 / 127.;
            let angle = 2.4 * t;
            BoneKeyframe {
                t,
                translation: [2., 3., 4.],
                rotation_quat: [angle.sin(), 0., 0., angle.cos()],
                frame_index: i,
                easing: EasingKind::Linear,
                ..Default::default()
            }
        })
        .collect();
    let mut mixed = vec![keys[72].clone(), keys[2].clone(), keys[2].clone()];
    mixed[0].rotation_quat = [1., 2., 3., 4.];
    mixed[1].bend = 1.;
    mixed[1].twist_yaw = 0.4;
    mixed[2].scale = [3.; 3];
    mixed[2].ik_target_delta = [1., 0., 0.];
    mixed[2].easing = EasingKind::StepHold;
    let mut tracks: Vec<_> = (0..8)
        .map(|i| BoneTrack {
            bone_id: i.to_string(),
            keyframes: keys.clone(),
        })
        .collect();
    tracks.push(BoneTrack {
        bone_id: "mixed".into(),
        keyframes: mixed,
    });
    tracks.push(BoneTrack {
        bone_id: "empty".into(),
        keyframes: vec![],
    });
    let clip = MotionClip3D {
        id: "move".into(),
        duration_ms: 1600,
        mode: LoopMode::Loop,
        art_tick_hz: 24,
        tracks,
    };
    RigTemplate {
        id: "rig".into(),
        bones: vec![],
        clips: vec![clip.clone(), clip],
        walk_reference_speed: 0.,
        sockets: vec![],
        extensions: None,
    }
}

#[cfg(feature = "compact")]
#[test]
fn compact_tiers_keep_chunk_payloads_and_partial_reads() {
    let mut scene = world();
    scene.surfels.push(shell(16_387, true));
    let fast = scene.encode_vxc().unwrap();
    let compact = crate::v6::encode_compact(&scene).unwrap();
    assert!(compact.len() < fast.len());
    let limits = VoxletLimits::default();
    let a = VxcCoreArchive::open(&fast, &limits).unwrap();
    let b = VxcCoreArchive::open(&compact, &limits).unwrap();
    assert_eq!(a.chunks().len(), b.chunks().len());
    for (old, new) in a.chunks().iter().zip(b.chunks()) {
        assert!(new.compressed_len <= old.compressed_len);
        assert_eq!(new.checksum, old.checksum);
        assert_eq!(new.uncompressed_len, old.uncompressed_len);
        assert_eq!(
            a.payload(old.kind, old.asset_index, old.sub_index).unwrap(),
            b.payload(old.kind, old.asset_index, old.sub_index).unwrap(),
        );
    }
    for tier in 0..3 {
        assert_eq!(
            a.decode_surfel_up_to_lod(0, tier).unwrap().points,
            b.decode_surfel_up_to_lod(0, tier).unwrap().points
        );
    }
    assert_eq!(
        b.decode_full().unwrap().surfels[0].points,
        scene.surfels[0].points
    );
}

#[test]
fn reject_old_scene_headers_on_all_read_paths() {
    let limits = VoxletLimits::default();
    let mut bytes = world().encode_vxc().unwrap();
    for version in [2u16, 3, 4, 5, 7] {
        bytes[4..6].copy_from_slice(&version.to_le_bytes());
        assert!(
            matches!(VoxletWorldBundle::decode_vxc(&bytes,&limits),Err(FormatError::UnsupportedVersion(v)) if v == version)
        );
        assert!(crate::v6::decode_reusable(&bytes, &limits).is_err());
        assert!(crate::v6::clip_ids(&bytes, &limits).is_err());
    }
}

#[test]
fn moving_card_320_frames_and_edge_blocks() {
    for (w, h, count) in [(256, 256, 320), (19, 13, 53), (1, 3, 25)] {
        let mut b = world();
        b.cards.push(moving(w, h, count));
        let encoded = b.encode_vxc().unwrap();
        if w == 256 {
            assert!(encoded.len() * 2 < serialize(&b.cards).unwrap().len());
        }
        let archive = VxcCoreArchive::open(&encoded, &VoxletLimits::default()).unwrap();
        assert_eq!(
            archive
                .chunks()
                .iter()
                .filter(|e| e.kind == CardGop)
                .count(),
            count.div_ceil(24)
        );
        let decoded = archive.decode_full().unwrap();
        assert_eq!(
            decoded.cards[0].indexed_delta_frames,
            b.cards[0].indexed_delta_frames
        );
        assert_eq!(
            decoded.cards[0].decode_indexed_frames(),
            b.cards[0].decode_indexed_frames()
        );
        assert_eq!(
            decoded.cards[0].decode_true_color_frame_rgba(count - 1),
            b.cards[0].decode_true_color_frame_rgba(count - 1)
        );
    }
}

#[test]
fn skin_modes_local_deltas_and_remainder_are_bit_exact() {
    for extended in [false, true] {
        let mut b = world();
        b.surfels.push(shell(16387, extended));
        let encoded = b.encode_vxc().unwrap();
        if !extended {
            assert!(encoded.len() < serialize(&b.surfels).unwrap().len());
        }
        let archive = VxcCoreArchive::open(&encoded, &VoxletLimits::default()).unwrap();
        let partial = archive.decode_surfel_up_to_lod(0, 1).unwrap();
        assert_eq!(partial.points[..], b.surfels[0].points[..16380]);
        assert_eq!(archive.decode_full().unwrap().surfels, b.surfels);
        assert_eq!(
            VoxletWorldBundle::decode_vxc(&encoded, &VoxletLimits::default())
                .unwrap()
                .surfels,
            b.surfels
        );
    }
}

#[test]
fn retained_surfel_tiers_follow_content_across_reorders_and_track_edits() {
    let mut b = world();
    b.rigs.push(rig());
    b.surfels = vec![shell(181, false), shell(220, true)];
    b.surfels[1].id = "other".into();
    let mut bytes = b.encode_vxc().unwrap();
    let limits = VoxletLimits::default();
    let (_, cache) = VxcCoreArchive::open(&bytes, &limits)
        .unwrap()
        .decode_reusable()
        .unwrap();
    bytes.fill(0);
    b.rigs[0].clips.pop();
    b.rigs[0].clips[0].duration_ms += 123;
    b.surfels.swap(0, 1);
    for s in &b.surfels {
        assert_eq!(cache.get(s).unwrap().unwrap().len(), 3);
    }
    assert_eq!(
        crate::v6::encode_with_cache(&b, Some(&cache)).unwrap(),
        b.encode_vxc().unwrap()
    );

    for change in 0..4 {
        let mut edit = b.clone();
        let s = &mut edit.surfels[0];
        match change {
            0 => s.points[100][3] ^= 1,
            1 => s.bounds_min[0] = -0.0,
            2 => s.skin.as_mut().unwrap().influences[50][0] ^= 1,
            _ => s.skin.as_mut().unwrap().extended_joints[90][0] ^= 1,
        }
        assert!(cache.get(s).unwrap().is_none());
        assert!(cache.get(&edit.surfels[1]).unwrap().is_some());
        assert_eq!(
            crate::v6::encode_with_cache(&edit, Some(&cache)).unwrap(),
            edit.encode_vxc().unwrap()
        );
    }
}

#[test]
fn independent_chunks_survive_corrupt_neighbors() {
    let mut b = world();
    b.cards.push(moving(19, 13, 55));
    b.rigs.push(rig());
    b.surfels.push(shell(201, true));
    let mut bytes = b.encode_vxc().unwrap();
    assert_eq!(&bytes[..8], b"VXC1\x06\0\0\0");
    let limits = VoxletLimits::default();
    let entries = VxcCoreArchive::open(&bytes, &limits)
        .unwrap()
        .chunks()
        .to_vec();
    for e in &entries {
        if !matches!(
            (e.kind, e.sub_index),
            (Manifest, 0) | (CardGop, 1) | (RigClip, 1) | (SurfelLodTier, 0)
        ) {
            bytes[e.offset as usize + e.compressed_len as usize - 1] ^= 1;
        }
    }
    let a = VxcCoreArchive::open(&bytes, &limits).unwrap();
    let m = a.decode_manifest().unwrap();
    assert_eq!(m.card_frame_counts, [[55, 0, 0]]);
    assert_eq!(m.rig_clip_counts, [2]);
    assert_eq!(
        a.decode_card_gop(0, 1).unwrap(),
        b.cards[0].decode_indexed_frames()[24..48]
    );
    assert_eq!(a.decode_rig_clip(0, 1).unwrap().tracks.len(), 10);
    let coarse = a.decode_surfel_up_to_lod(0, 0).unwrap();
    assert_eq!(coarse.points[..], b.surfels[0].points[..65]);
    assert_eq!(coarse.skin.unwrap().influences.len(), 65);
    assert_eq!(coarse.lod_levels.len(), 1);
    assert!(a.decode_card_gop(0, 0).is_err());
    assert!(a.decode_rig_clip(0, 0).is_err());
    assert!(a.decode_surfel_up_to_lod(0, 1).is_err());
    assert!(a.decode_full().is_err());
    assert!(a.decode_reusable().is_err());
    bytes[entries[0].offset as usize] ^= 1;
    let a = VxcCoreArchive::open(&bytes, &limits).unwrap();
    assert!(a.decode_manifest().is_err());
    assert!(a.decode_card_gop(0, 1).is_ok());
    assert!(a.decode_rig_clip(0, 1).is_ok());
    assert!(a.decode_surfel_up_to_lod(0, 0).is_ok());
}

#[test]
fn raw_cards_and_sparse_bricks() {
    let mut b = world();
    let mut c = moving(2, 2, 0);
    c.frames = vec![vec![1, 2, 3, 4]; 27];
    b.cards.push(c.clone());
    c.rgba_frames = vec![vec![23; 16]; 32];
    b.cards.push(c);
    let mut words = vec![0; SURFACE_BLOCK_WORDS];
    for i in [0, 31, 32, 510, 511] {
        words[i * 2] = 0xff123456;
        words[i * 2 + 1] = noise(i as u32);
    }
    words[105] = 7;
    b.bricks.push(VoxelBrickAsset {
        id: "brick".into(),
        dims: [16, 8, 8],
        pivot: [0.; 3],
        frames: vec![
            VoxelBrickFrame {
                name: "shell".into(),
                voxels: vec![],
                sparse_surface: Some(SparseSurfaceVolume {
                    grid_dims: [2, 1, 1],
                    macro_cells: vec![0, SURFACE_EMPTY_CELL],
                    blocks: vec![words],
                }),
            },
            VoxelBrickFrame {
                name: "dense".into(),
                voxels: vec![0; 1024],
                sparse_surface: None,
            },
        ],
    });
    b.chunks.push(SparseWorldChunk::from_dense(
        [0; 3],
        &vec![5; CHUNK_SIDE.pow(3)],
    ));
    let v = b.encode_vxc().unwrap();
    let a = VxcCoreArchive::open(&v, &VoxletLimits::default()).unwrap();
    assert_eq!(a.decode_card_gop(0, 1).unwrap(), b.cards[0].frames[24..]);
    assert_eq!(
        a.decode_card_gop(1, 1).unwrap(),
        b.cards[1].rgba_frames[24..]
    );
    assert!(a.payload(BrickFrame, 0, 0).unwrap().len() < 256);
    assert_eq!(
        serialize(&a.decode_full().unwrap()).unwrap(),
        serialize(&b).unwrap()
    );
}

#[test]
fn directory_guardrails_precede_payload_access() {
    let mut b = world();
    b.cards.push(moving(16, 16, 25));
    let bytes = b.encode_vxc().unwrap();
    let limits = VoxletLimits::default();
    let a = VxcCoreArchive::open(&bytes, &limits).unwrap();
    let end = HEADER_SIZE + ENTRY_SIZE * a.chunks().len();
    assert_eq!(a.chunks()[0].offset as usize, end);
    let total: usize = a.chunks().iter().map(|e| e.uncompressed_len as usize).sum();
    for cut in [0, 6, 19, end - 1, bytes.len() - 1] {
        assert!(VxcCoreArchive::open(&bytes[..cut], &limits).is_err());
    }
    for limits in [
        VoxletLimits {
            max_uncompressed_bytes: total - 1,
            ..limits
        },
        VoxletLimits {
            max_chunks: 1,
            ..limits
        },
    ] {
        assert!(matches!(
            VxcCoreArchive::open(&bytes, &limits),
            Err(FormatError::LimitExceeded(_))
        ));
    }
    let mut broken = bytes.clone();
    broken[HEADER_SIZE] ^= 1;
    assert!(matches!(
        VxcCoreArchive::open(&broken, &limits),
        Err(FormatError::ChecksumMismatch { .. })
    ));
    for (start, value) in [
        (2, vec![2]),
        (12, u64::MAX.to_le_bytes().to_vec()),
        (12, vec![0; 8]),
        (20, u32::MAX.to_le_bytes().to_vec()),
        (0, vec![99, 0]),
    ] {
        let mut broken = bytes.clone();
        broken[HEADER_SIZE + start..HEADER_SIZE + start + value.len()].copy_from_slice(&value);
        let sum = fnv1a_64(&broken[HEADER_SIZE..end]);
        broken[12..20].copy_from_slice(&sum.to_le_bytes());
        assert!(matches!(
            VxcCoreArchive::open(&broken, &limits),
            Err(FormatError::Codec(_))
        ));
    }
    let mut broken = bytes;
    broken[HEADER_SIZE + ENTRY_SIZE - 1] ^= 1;
    let sum = fnv1a_64(&broken[HEADER_SIZE..end]);
    broken[12..20].copy_from_slice(&sum.to_le_bytes());
    let a = VxcCoreArchive::open(&broken, &limits).unwrap();
    assert!(matches!(
        a.decode_manifest(),
        Err(FormatError::ChecksumMismatch { .. })
    ));
}

#[test]
fn rigid_surface_contacts_survive_scene_reassembly_without_changing_other_rigs() {
    let mut b = world();
    let mut attached = rig();
    attached.clips.truncate(1);
    attached.clips[0].tracks.truncate(1);
    attached.bones.push(RigBoneSpec {
        id: "0".into(),
        parent_index: None,
        rest_offset: [0.; 3],
        rest_rotation_quat: [0., 0., 0., 1.],
        rest_scale: [1.; 3],
        visual: BoneVisual::Empty,
    });
    let mut skinned = attached.clone();
    skinned.id = "skinned".into();
    b.rigs = vec![attached, skinned];
    let mut rigid = shell(100, false);
    rigid.skin = None;
    let mut skin = shell(100, false);
    skin.id = "skin".into();
    let stream = skin.skin.as_mut().unwrap();
    stream.joint_palette = vec![0];
    stream.influences.fill([0, 255]);
    b.surfels = vec![rigid, skin];
    let identity = std::array::from_fn(|i| if i % 5 == 0 { 1. } else { 0. });
    for (i, inverse_bind_matrices) in [vec![], vec![identity]].into_iter().enumerate() {
        b.surfel_bindings.push(SurfelRigBinding {
            rig_id: b.rigs[i].id.clone(),
            surfel_id: b.surfels[i].id.clone(),
            root_bone_id: Some("0".into()),
            inverse_bind_matrices,
        });
    }
    let src = &b.rigs[0].clips[0];
    let compact = roundtrip_rig_clip(src).unwrap();
    let mut bytes = b.encode_vxc().unwrap();
    for _ in 0..2 {
        let (world, cache) = crate::v6::decode_reusable(&bytes, &VoxletLimits::default()).unwrap();
        let rigid = &world.rigs[0].clips[0];
        let skinned = &world.rigs[1].clips[0];
        assert_eq!(serialize(skinned).unwrap(), serialize(&compact).unwrap());
        assert_ne!(serialize(skinned).unwrap(), serialize(src).unwrap());
        assert_eq!(
            rigid.tracks[0].keyframes.len(),
            src.tracks[0].keyframes.len()
        );
        for (a, b) in src.tracks[0]
            .keyframes
            .iter()
            .zip(&rigid.tracks[0].keyframes)
        {
            let q = a.rotation_quat;
            assert!(q == b.rotation_quat || q.map(|v| -v) == b.rotation_quat);
        }
        bytes = crate::v6::encode_with_cache(&world, Some(&cache)).unwrap();
    }
}

#[test]
fn sparse_tracks_share_times_and_bound_rotation_error() {
    let mut clip = rig().clips.remove(0);
    let raw = serialize(&clip).unwrap();
    let packed = rig_codec::encode(&clip, Rotations::Compact).unwrap();
    assert!(packed.len() * 6 < raw.len());
    eprintln!("rig {} -> {} bytes", raw.len(), packed.len());
    let mut random = BoneTrack {
        bone_id: "random".into(),
        keyframes: vec![],
    };
    for i in 0..4096 {
        let q = [0, 1, 2, 3].map(|k| noise(i * 4 + k) as i32 as f32);
        let len = q.iter().map(|v| v * v).sum::<f32>().sqrt();
        random.keyframes.push(BoneKeyframe {
            t: i as f32 / 4096.,
            rotation_quat: q.map(|v| v / len),
            ..Default::default()
        });
    }
    clip.tracks.push(random);
    let data = rig_codec::encode(&clip, Rotations::Compact).unwrap();
    let mut budget = VoxletLimits::default().max_uncompressed_bytes;
    let mut restored = rig_codec::decode(&data, &mut budget).unwrap();
    for pair in restored.tracks.last().unwrap().keyframes.windows(2) {
        let dot = pair[0]
            .rotation_quat
            .iter()
            .zip(pair[1].rotation_quat)
            .map(|(a, b)| a * b)
            .sum::<f32>();
        assert!(dot >= 0.0);
    }
    let mut max_error = 0f64;
    for (src, dst) in clip.tracks.iter().zip(&mut restored.tracks) {
        for (a, b) in src.keyframes.iter().zip(&mut dst.keyframes) {
            let q = a.rotation_quat.map(f64::from);
            let r = b.rotation_quat.map(f64::from);
            let norm = |q: [f64; 4]| q.iter().map(|v| v * v).sum::<f64>().sqrt();
            if (norm(q) - 1.).abs() > 1e-3 {
                assert_eq!(q, r);
            }
            let cos = q.iter().zip(r).map(|(a, b)| a * b).sum::<f64>().abs() / (norm(q) * norm(r));
            max_error = max_error.max(2. * cos.min(1.).acos());
            b.rotation_quat = a.rotation_quat;
        }
    }
    eprintln!("max rotation error {max_error} rad");
    assert!(max_error < 0.002);
    assert_eq!(serialize(&restored).unwrap(), serialize(&clip).unwrap());
}

#[test]
fn uncalibrated_unskinned_surface_is_one_self_contained_tier() {
    let mut b = world();
    let mut asset = shell(129, false);
    asset.skin = None;
    asset.lod_levels.clear();
    for (i, p) in asset.points.iter_mut().enumerate() {
        *p = [0, 1, 2, 3].map(|k| noise(4 * i as u32 + k));
    }
    b.surfels.push(asset);
    let bytes = b.encode_vxc().unwrap();
    let limits = VoxletLimits::default();
    let archive = VxcCoreArchive::open(&bytes, &limits).unwrap();
    assert_eq!(archive.decode_manifest().unwrap().surfels[0].tier_count, 1);
    assert_eq!(archive.decode_surfel_up_to_lod(0, 0).unwrap(), b.surfels[0]);
    let small = VoxletLimits {
        max_surfel_points_per_asset: 128,
        ..limits
    };
    let archive = VxcCoreArchive::open(&bytes, &small).unwrap();
    assert!(matches!(
        archive.decode_surfel_up_to_lod(0, 0),
        Err(FormatError::LimitExceeded(_))
    ));
    assert!(matches!(
        archive.decode_full(),
        Err(FormatError::LimitExceeded(_))
    ));
}

#[test]
fn rejects_duplicate_addresses_overlap_and_oversized_expanded_frames() {
    let mut b = world();
    let mut card = moving(128, 128, 1);
    card.indexed_delta_frames.resize(24, vec![0; 128 * 128]);
    b.cards.push(card);
    let bytes = b.encode_vxc().unwrap();
    let limits = VoxletLimits::default();
    let a = VxcCoreArchive::open(&bytes, &limits).unwrap();
    let total = a.chunks().iter().map(|c| c.uncompressed_len as usize).sum();
    let tight = VoxletLimits {
        max_uncompressed_bytes: total,
        ..limits
    };
    let a = VxcCoreArchive::open(&bytes, &tight).unwrap();
    assert!(a.decode_manifest().is_ok());
    assert!(matches!(
        a.decode_card_gop(0, 0),
        Err(FormatError::LimitExceeded(_))
    ));
    let end = HEADER_SIZE + ENTRY_SIZE * a.chunks().len();
    for range in [0..2, 12..20] {
        let mut broken = bytes.clone();
        broken.copy_within(
            HEADER_SIZE + range.start..HEADER_SIZE + range.end,
            HEADER_SIZE + ENTRY_SIZE + range.start,
        );
        let checksum = fnv1a_64(&broken[HEADER_SIZE..end]);
        broken[12..20].copy_from_slice(&checksum.to_le_bytes());
        assert!(matches!(
            VxcCoreArchive::open(&broken, &limits),
            Err(FormatError::Codec(_))
        ));
    }
}

#[test]
fn shared_points_preserve_vector_encoding_and_isolate_edits() {
    let mut a = shell(100, false);
    let b = a.clone();
    assert_eq!(a.points.as_ptr(), b.points.as_ptr());
    assert_eq!(
        bincode::serialize(&a.points).unwrap(),
        bincode::serialize(a.points.as_slice()).unwrap()
    );
    let original = b.points[3];
    a.points[3][2] ^= 1;
    assert_eq!(b.points[3], original);
    assert_ne!(a.points[3], original);
    let detached = a.points.as_ptr();
    a.points[4][2] ^= 1;
    assert_eq!(detached, a.points.as_ptr());
}

#[cfg(feature = "compact")]
mod compact;
