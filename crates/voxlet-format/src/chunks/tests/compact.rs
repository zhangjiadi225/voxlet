use super::*;
use crate::surfel::{SurfelMorphDelta, SurfelMorphTable, SurfelMorphTarget};

fn restore(kind: VxcChunkKind, sub: u32, data: &[u8], len: usize) -> Result<Vec<u8>> {
    dense::unpack(kind, sub, data, len, &mut None)
}

#[test]
fn adjacent_joint_pairs_and_mixed_skins_preserve_every_plane() {
    let mut asset = shell(4103, false);
    asset.lod_levels.clear();
    for (i, p) in asset.points.iter_mut().enumerate() {
        let i = i as u32;
        // Small rank table, repeated strides with escapes and high entropy.
        p[0] = (i % 16) | ((i * 13 + if i.is_multiple_of(20) { i } else { 0 }) << 16);
        p[1] = noise(i);
        p[2] = noise(i + 1);
        p[3] = noise(i + 2);
    }
    for (i, skin) in asset
        .skin
        .as_mut()
        .unwrap()
        .influences
        .iter_mut()
        .enumerate()
    {
        let w = i as u8;
        let j = w % 255;
        *skin = [
            u32::from_le_bytes([j, j + 1, 0, 0]),
            u32::from_le_bytes([w, 255 - w, 0, 0]),
        ];
    }
    for source in [Some(asset.clone()), Some(shell(4103, true)), None] {
        let mut test = source.unwrap_or_else(|| {
            let mut a = asset.clone();
            a.skin = None;
            a
        });
        test.lod_levels.clear();
        let tier = surfel_codec::encode(&test, 0).unwrap();
        let compressed = dense::pack(SurfelLodTier, 0, &tier.raw, Some(&tier)).unwrap();
        assert_eq!(
            restore(SurfelLodTier, 0, &compressed, tier.raw.len()).unwrap(),
            tier.raw
        );
        assert!(restore(SurfelLodTier, 0, &compressed, tier.raw.len() - 1).is_err());
        let mut world = world();
        world.surfels.push(test.clone());
        let bytes = crate::v6::encode_compact(&world).unwrap();
        let decoded = crate::v6::decode(&bytes, &VoxletLimits::default()).unwrap();
        assert_eq!(
            serialize(&decoded.surfels[0]).unwrap(),
            serialize(&test).unwrap()
        );
    }
}

#[test]
fn sparse_columns_preserve_indices_signed_zero_and_non_decimal_values() {
    let rows = (0..170)
        .map(|i| SurfelMorphDelta {
            point_index: i * 350,
            pos_delta: [-0., (i as f32 - 5.) / 10000., 0.],
            normal_delta: [f32::from_bits(0x3fe03334 + i), 0., 0.],
            radius_delta: i as f32 / 100.,
        })
        .collect();
    let table = SurfelMorphTable {
        targets: vec![
            SurfelMorphTarget {
                name: "test".into(),
                max_displacement: 2.,
                deltas: rows,
            },
            SurfelMorphTarget {
                name: "empty".into(),
                max_displacement: 0.,
                deltas: vec![],
            },
        ],
        max_influences_per_point: 1,
    };
    let raw = serialize(&(29u32, table)).unwrap();
    let packed = dense::pack(VxcChunkKind::SurfelMorphTable, 0, &raw, None).unwrap();
    assert_eq!(&packed[..4], &raw[..4]);
    assert!(packed.len() < raw.len() / 2);
    assert_eq!(
        restore(VxcChunkKind::SurfelMorphTable, 0, &packed, raw.len()).unwrap(),
        raw
    );
    assert!(restore(VxcChunkKind::SurfelMorphTable, 0, &packed, raw.len() - 1).is_err());
}

#[test]
fn curves_keep_sparse_duplicate_keys_constant_channels_and_rotation_escapes() {
    let clip = rig().clips.remove(0);
    for precision in [Rotations::Exact, Rotations::Compact] {
        let raw = rig_codec::encode(&clip, precision).unwrap();
        let packed = dense::pack(RigClip, 0, &raw, None).unwrap();
        assert_eq!(restore(RigClip, 0, &packed, raw.len()).unwrap(), raw);
        let mut trailing = packed.clone();
        trailing.push(0);
        assert!(restore(RigClip, 0, &trailing, raw.len()).is_err());
        let mut over = packed.clone();
        over[..4].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(restore(RigClip, 0, &over, raw.len()).is_err());
        for len in [0, 3, packed.len() / 2, packed.len() - 2] {
            assert!(restore(RigClip, 0, &packed[..len], raw.len()).is_err());
        }
    }
}

#[test]
fn repacking_keeps_historical_exact_rotations_and_never_expands_blocks() {
    let limits = VoxletLimits::default();
    let mut scene = world();
    scene.rigs.push(rig());
    scene.surfels.push(shell(512, false));
    let standard = scene.encode_vxc().unwrap();
    let archive = VxcCoreArchive::open(&standard, &limits).unwrap();
    // Historical encoders could use full precision even without rigid attachments.
    let exact = rig_codec::encode(&scene.rigs[0].clips[0], Rotations::Exact).unwrap();
    assert_ne!(archive.payload(RigClip, 0, 0).unwrap().as_ref(), exact);
    let mut writer = directory::Writer::new(archive.chunks().len(), 0, false).unwrap();
    for &entry in archive.chunks() {
        if entry.kind == RigClip && entry.sub_index == 0 {
            writer.push(RigClip, 0, 0, &exact).unwrap();
        } else {
            let (_, stored) = archive
                .stored(entry.kind, entry.asset_index, entry.sub_index)
                .unwrap();
            writer.append(entry, stored);
        }
    }
    let original = writer.finish();
    let (_, packed) = crate::v6::repack_compact(&original, &limits).unwrap();
    assert!(packed.len() < original.len());
    let before = VxcCoreArchive::open(&original, &limits).unwrap();
    let after = VxcCoreArchive::open(&packed, &limits).unwrap();
    assert_eq!(before.chunks().len(), after.chunks().len());
    for entry in before.chunks() {
        let (kind, asset, sub) = (entry.kind, entry.asset_index, entry.sub_index);
        assert!(after.stored(kind, asset, sub).unwrap().0.compressed_len <= entry.compressed_len);
        assert_eq!(
            before.payload(kind, asset, sub).unwrap(),
            after.payload(kind, asset, sub).unwrap()
        );
    }
    assert_eq!(
        crate::v6::repack_compact(&packed, &limits).unwrap().1,
        packed
    );
    let tight = VoxletLimits {
        max_chunks: 1,
        ..limits
    };
    assert!(crate::v6::repack_compact(&packed, &tight).is_err());
    let mut damaged = packed;
    *damaged.last_mut().unwrap() ^= 1;
    assert!(crate::v6::repack_compact(&damaged, &VoxletLimits::default()).is_err());
}

#[test]
fn only_unchanged_tiers_are_shared_and_corrupt_neighbors_stay_isolated() {
    let mut scene = world();
    scene.surfels.push(shell(8192, false));
    scene.rigs.push(rig());
    let limits = VoxletLimits::default();
    let original = crate::v6::encode_compact(&scene).unwrap();
    let ranges = crate::v6::storage_ranges(&original, &limits).unwrap();
    assert!(ranges
        .windows(2)
        .all(|pair| pair[0].1.end <= pair[1].1.start));
    let sections = |b: &[u8], wanted| {
        crate::v6::storage_ranges(b, &limits)
            .unwrap()
            .into_iter()
            .filter_map(|(kind, r)| (kind == wanted).then(|| b[r].to_vec()))
            .collect::<Vec<_>>()
    };
    scene.rigs[0].clips[0].duration_ms += 1;
    let changed = crate::v6::encode_compact(&scene).unwrap();
    assert_ne!(sections(&original, RigClip), sections(&changed, RigClip));
    assert_eq!(
        sections(&original, SurfelLodTier),
        sections(&changed, SurfelLodTier)
    );
    let archive = VxcCoreArchive::open(&original, &limits).unwrap();
    let entry = archive
        .chunks()
        .iter()
        .find(|e| e.kind == RigClip && e.flags == dense::DENSE)
        .unwrap();
    let mut broken = original.clone();
    broken[entry.offset as usize + 4] ^= 0x48;
    let archive = VxcCoreArchive::open(&broken, &limits).unwrap();
    assert!(archive.decode_rig_clip(0, entry.sub_index).is_err());
    assert_eq!(
        archive.decode_surfel_up_to_lod(0, 0).unwrap().points.len(),
        65
    );
    let mut record = [0u8; ENTRY_SIZE];
    record[3] = dense::DENSE;
    record[0] = Manifest as u8;
    assert!(VxcChunkEntry::parse(&record).is_err());
    record[0] = RigClip as u8;
    record[2] = VxcChunkCodec::Lz4 as u8;
    assert!(VxcChunkEntry::parse(&record).is_err());
    record[2] = 0;
    record[3] = 2;
    assert!(VxcChunkEntry::parse(&record).is_err());
}
