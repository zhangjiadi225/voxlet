use super::*;
use crate::{
    BoneKeyframe, BoneTrack, LayerSampling, LayerTile, LiveLayer, LiveLayers, PixelCardAsset,
    VoxletAssetPack, VXPACK_SCHEMA_VERSION_V6,
};

fn layered() -> VoxletWorldBundle {
    let mut bundle = base_bundle();
    bundle.cards.push(PixelCardAsset {
        id: "ink".into(),
        width: 2,
        height: 1,
        pivot_uv: [0.5, 0.5],
        facing: Default::default(),
        frames: vec![],
        rgba_frames: vec![vec![245, 26, 45, 1, 11, 22, 33, 255]],
        card_palette: vec![],
        indexed_delta_frames: vec![],
    });
    let mut rig = bundle.rigs[0].clone();
    rig.id = "layers".into();
    rig.bones.push(RigBoneSpec {
        id: "eye".into(),
        parent_index: Some(0),
        rest_offset: [1., 0., 0.],
        ..rig.bones[0].clone()
    });
    rig.clips[0].tracks.push(BoneTrack {
        bone_id: "eye".into(),
        keyframes: vec![BoneKeyframe {
            frame_index: u16::MAX,
            ..Default::default()
        }],
    });
    let layer = LiveLayer {
        bone_index: 0,
        pivot: [0., 0.],
        frames: vec![LayerTile {
            card_id: "ink".into(),
            origin: [2, 1],
        }],
        anchors: BTreeMap::from([("joint".into(), [2.5, 1.])]),
        sampling: LayerSampling::Linear,
        mask_bone: None,
        mask_only: false,
    };
    let eye = LiveLayer {
        bone_index: 1,
        pivot: [1., 0.],
        sampling: LayerSampling::Nearest,
        ..layer.clone()
    };
    rig.extensions = Some(RigExtensions {
        live_layers: Some(LiveLayers {
            canvas: [4, 2],
            world_height: 1.,
            layers: vec![eye, layer],
        }),
        ..Default::default()
    });
    bundle.rigs.push(rig);
    bundle
}

#[test]
fn empty_extensions_preserve_core_bytes_and_mixed_rigs_roundtrip() {
    let limits = VoxletLimits::default();
    let mut plain = base_bundle();
    let scene = plain.encode_vxc().unwrap();
    let pack = pack_from(&plain).encode_vxpack().unwrap();
    plain.rigs[0].extensions = Some(Default::default());
    assert_eq!(scene, plain.encode_vxc().unwrap());
    assert_eq!(pack, pack_from(&plain).encode_vxpack().unwrap());

    let bundle = layered();
    assert_eq!(bundle.required_v6_capabilities(), CAP_LIVE_LAYERS);
    let scene = bundle.encode_vxc().unwrap();
    let (decoded, cache) = decode_reusable(&scene, &limits).unwrap();
    assert_eq!(scene, encode_with_cache(&decoded, Some(&cache)).unwrap());
    let mut pack = pack_from(&bundle).encode_vxpack().unwrap();
    assert_eq!(pack[4] as u16, VXPACK_SCHEMA_VERSION_V6);
    let copy = VoxletAssetPack::decode_vxpack(&pack, &limits).unwrap();
    for loaded in [&decoded.rigs, &copy.rigs] {
        assert!(loaded[0].extensions.is_none());
        assert_eq!(loaded[1].extensions, bundle.rigs[1].extensions);
        assert_eq!(
            loaded[1].clips[0].tracks[0].keyframes[0].frame_index,
            u16::MAX
        );
    }
    assert_eq!(decoded.cards[0].rgba_frames, bundle.cards[0].rgba_frames);
    assert_eq!(copy.cards[0].rgba_frames, bundle.cards[0].rgba_frames);
    let small = VoxletLimits {
        max_instances_per_frame: 1,
        ..limits
    };
    assert!(decode(&scene, &small).is_err());
    assert!(VoxletAssetPack::decode_vxpack(&pack, &small).is_err());
    pack[4] = 5;
    assert!(VoxletAssetPack::decode_vxpack(&pack, &limits).is_err());
}

#[test]
fn invalid_bones_keys_and_pixel_data_rejected_before_writing_either_container() {
    let reject = |change: fn(&mut VoxletWorldBundle)| {
        let mut bundle = layered();
        change(&mut bundle);
        assert!(bundle.encode_vxc().is_err());
        assert!(pack_from(&bundle).encode_vxpack().is_err());
    };
    reject(|b| b.rigs[1].bones[0].parent_index = Some(1));
    reject(|b| b.rigs[1].bones[0].id = "*".into());
    reject(|b| b.rigs[1].bones[0].rest_rotation_quat = [0.; 4]);
    reject(|b| b.rigs[1].clips[0].tracks[0].keyframes[0].frame_index = 1);
    reject(|b| {
        b.rigs[1].clips[0].tracks[0]
            .keyframes
            .push(BoneKeyframe::default())
    });
    reject(|b| b.cards.clear());
    reject(|b| b.cards.push(b.cards[0].clone()));
    reject(|b| b.cards[0].rgba_frames[0].truncate(7));
    reject(|b| b.cards[0].rgba_frames.push(vec![0; 8]));
}

/// Rewrite the last chunk as raw bytes with valid checksums to exercise the
/// layer decoder itself, beyond the outer archive integrity checks.
fn forged_table(raw: &[u8]) -> Vec<u8> {
    let mut bytes = layered().encode_vxc().unwrap();
    let count = u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize;
    let end = HEADER_SIZE + count * ENTRY_SIZE;
    let entry = &mut bytes[end - ENTRY_SIZE..end];
    assert_eq!(entry[0], VxcChunkKind::LiveLayers as u8);
    let offset = u64::from_le_bytes(entry[12..20].try_into().unwrap()) as usize;
    entry[2] = crate::VxcChunkCodec::Raw as u8;
    entry[20..24].copy_from_slice(&(raw.len() as u32).to_le_bytes());
    entry[24..28].copy_from_slice(&(raw.len() as u32).to_le_bytes());
    entry[28..36].copy_from_slice(&fnv1a_64(raw).to_le_bytes());
    let checksum = fnv1a_64(&bytes[HEADER_SIZE..end]);
    bytes[12..20].copy_from_slice(&checksum.to_le_bytes());
    bytes.truncate(offset);
    bytes.extend_from_slice(raw);
    bytes
}

#[test]
fn malformed_counts_tiles_pivots_and_missing_layer_chunks_fail_closed() {
    let limits = VoxletLimits::default();
    let mut missing = base_bundle().encode_vxc().unwrap();
    missing[4] = VXC_SCHEMA_VERSION_V6 as u8;
    missing[6] = CAP_LIVE_LAYERS as u8;
    assert!(decode(&missing, &limits).is_err());
    assert!(decode(&forged_table(&u64::MAX.to_le_bytes()), &limits).is_err());
    assert!(decode(&forged_table(&0u64.to_le_bytes()), &limits).is_err());
    let reject = |change: fn(&mut LiveLayers)| {
        let mut bundle = layered();
        let ext = bundle.rigs[1].extensions.as_mut().unwrap();
        change(ext.live_layers.as_mut().unwrap());
        let raw = crate::live_layers::encode_table(&bundle.rigs).unwrap();
        assert!(decode(&forged_table(&raw), &limits).is_err());
    };
    reject(|live| live.layers[0].frames[0].origin = [u16::MAX, 1]);
    reject(|live| live.layers[0].pivot[0] = f32::NAN);
    reject(|live| live.layers[0].bone_index = 0);
    reject(|live| live.layers[0].bone_index = 2);
    reject(|live| live.layers[0].frames.clear());
    reject(|live| live.canvas = [u16::MAX; 2]);
}

#[test]
fn packs_reject_forged_layer_counts_missing_and_unknown_flags() {
    let limits = VoxletLimits::default();
    let bundle = layered();
    let pack = pack_from(&bundle).encode_vxpack().unwrap();
    let table = crate::live_layers::encode_table(&bundle.rigs).unwrap();
    let raw = lz4_flex::decompress_size_prepended(&pack[14..]).unwrap();
    assert!(raw.ends_with(&table));
    let start = raw.len() - table.len();
    let reject = |payload: &[u8]| {
        let mut bad = pack[..6].to_vec();
        bad.extend(fnv1a_64(payload).to_le_bytes());
        bad.extend(lz4_flex::compress_prepend_size(payload));
        assert!(VoxletAssetPack::decode_vxpack(&bad, &limits).is_err());
    };
    reject(&raw[..start]);
    let mut bad = raw.clone();
    bad[..4].copy_from_slice(&0u32.to_le_bytes());
    reject(&bad);
    bad[..4].copy_from_slice(&(CAP_LIVE_LAYERS | 1 << 30).to_le_bytes());
    reject(&bad);
    let mut bad = raw;
    bad[start..start + 8].copy_from_slice(&u64::MAX.to_le_bytes());
    reject(&bad);
}

#[test]
fn mask_capability_requires_live_layers_even_for_clip_inventory() {
    let limits = VoxletLimits::default();
    let mut scene = base_bundle().encode_vxc().unwrap();
    assert!(clip_ids(&scene, &limits).is_ok());
    scene[6] |= CAP_LAYER_MASKS as u8;
    assert!(decode(&scene, &limits).is_err());
    assert!(decode_reusable(&scene, &limits).is_err());
    assert!(clip_ids(&scene, &limits).is_err());
}

#[test]
fn only_masked_tables_require_the_extra_capability_and_matching_mask_column() {
    let limits = VoxletLimits::default();
    let mut bundle = layered();
    let old = crate::live_layers::encode_table(&bundle.rigs).unwrap();
    let mut plain = bundle.encode_vxc().unwrap();
    let ids = clip_ids(&plain, &limits).unwrap();
    plain[6] |= CAP_LAYER_MASKS as u8;
    assert!(decode(&plain, &limits).is_err());

    let layers = &mut bundle.rigs[1]
        .extensions
        .as_mut()
        .unwrap()
        .live_layers
        .as_mut()
        .unwrap()
        .layers;
    layers[0].mask_bone = Some(0);
    layers[1].mask_only = true;
    let caps = CAP_LIVE_LAYERS | CAP_LAYER_MASKS;
    assert_eq!(bundle.required_v6_capabilities(), caps);
    let table = crate::live_layers::encode_table(&bundle.rigs).unwrap();
    assert!(table.starts_with(&old));
    assert!(
        crate::live_layers::apply_table(&mut bundle.rigs, &table[..table.len() - 1], caps).is_err()
    );
    let mut scene = bundle.encode_vxc().unwrap();
    assert_eq!(clip_ids(&scene, &limits).unwrap(), ids);
    let decoded = decode(&scene, &limits).unwrap();
    assert_eq!(decoded.rigs[1].extensions, bundle.rigs[1].extensions);
    scene[6] &= !(CAP_LAYER_MASKS as u8);
    assert!(decode(&scene, &limits).is_err());

    let pack = pack_from(&bundle).encode_vxpack().unwrap();
    let decoded = VoxletAssetPack::decode_vxpack(&pack, &limits).unwrap();
    assert_eq!(decoded.required_capabilities(), caps);
    assert_eq!(decoded.rigs[1].extensions, bundle.rigs[1].extensions);
}

#[test]
fn invalid_mask_graphs_fail_before_either_container_is_written() {
    for (eye, base, only) in [
        (Some(1), None, false),
        (Some(42), None, false),
        (Some(0), Some(1), false),
        (None, None, true),
    ] {
        let mut bundle = layered();
        let layers = &mut bundle.rigs[1]
            .extensions
            .as_mut()
            .unwrap()
            .live_layers
            .as_mut()
            .unwrap()
            .layers;
        layers[0].mask_bone = eye;
        layers[1].mask_bone = base;
        layers[1].mask_only = only;
        assert!(bundle.encode_vxc().is_err());
        assert!(pack_from(&bundle).encode_vxpack().is_err());
    }
}
