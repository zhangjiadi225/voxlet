use super::*;
use crate::VoxletLimits;

fn source() -> PixelCardAsset {
    let rows = [
        [11, 22, 33, 0],
        [7, 8, 9, 1],
        [10, 12, 14, 127],
        [5, 3, 4, 128],
        [5, 3, 4, 254],
        [7, 8, 9, 255],
    ];
    PixelCardAsset {
        id: "test".into(),
        width: 3,
        height: 2,
        pivot_uv: [0.5; 2],
        facing: Default::default(),
        frames: vec![],
        rgba_frames: (0..50)
            .map(|i| {
                let mut pixels = rows;
                pixels.rotate_left(i % rows.len());
                pixels.concat()
            })
            .collect(),
        card_palette: vec![],
        indexed_delta_frames: vec![],
    }
}

#[test]
fn animation_retains_stable_ids_and_all_alpha_values_across_seeks() {
    let original = source();
    let mut card = original.clone();
    assert!(card.try_encode_grid_palette());
    assert_eq!(
        card.decode_all_true_color_frames_rgba(),
        original.rgba_frames
    );
    let mut cursor = IndexedDeltaAccessor::new(&card).unwrap();
    for frame in [0, 23, 24, 49, 4, 5, 5, 3] {
        let grid = GridFrame::new(&card, frame, Some(&mut cursor)).unwrap();
        assert_eq!(grid.id([1, 1]), Some(4));
        assert_eq!(grid.xy(4), Some([1, 1]));
        assert_eq!(grid.id([3, 0]), None);
        assert_eq!(grid.xy(6), None);
        assert_eq!(grid.particles().count(), 5);
        for id in 0..6 {
            assert_eq!(grid.color(id), original.grid_color(frame, id));
            assert_eq!(card.grid_color(frame, id), original.grid_color(frame, id));
        }
    }
}

#[test]
fn isolated_recolor_touches_only_entering_and_leaving_xor_samples() {
    let mut card = source();
    let mut expected = card.rgba_frames.clone();
    assert!(card.try_encode_grid_palette());
    let limits = VoxletLimits::default();
    for frame in [0, 23, 24, 49] {
        let old = card.indexed_delta_frames.clone();
        let rgba = [31, 64, 235, 9];
        let previous = card.grid_color(frame, 1).unwrap();
        assert_eq!(
            card.set_grid_color(frame, 1, GridColor::Rgba(rgba), &limits)
                .unwrap(),
            previous
        );
        expected[frame][4..8].copy_from_slice(&rgba);
        assert_eq!(card.decode_all_true_color_frames_rgba(), expected);
        for (f, (before, after)) in old.iter().zip(&card.indexed_delta_frames).enumerate() {
            for (id, (a, b)) in before.iter().zip(after).enumerate() {
                assert_eq!(a != b, id == 1 && (f == frame || f == frame + 1));
            }
        }
    }
    assert!(card
        .set_grid_color(50, 1, GridColor::Material(2), &limits)
        .is_err());
    assert!(card
        .set_grid_color(0, 6, GridColor::Rgba([0; 4]), &limits)
        .is_err());
    assert!(card
        .set_grid_color(0, 1, GridColor::Material(2), &limits)
        .is_err());
    assert_eq!(card.decode_all_true_color_frames_rgba(), expected);
}

#[test]
fn material_ids_and_full_palette_are_never_approximated() {
    let mut card = source();
    card.rgba_frames.clear();
    card.frames = vec![vec![0, 2, 0, 3, 0, 0]];
    let limits = VoxletLimits::default();
    assert_eq!(
        card.set_grid_color(0, 1, GridColor::Material(255), &limits)
            .unwrap(),
        GridColor::Material(2)
    );
    let grid = GridFrame::new(&card, 0, None).unwrap();
    assert_eq!(
        grid.particles().collect::<Vec<_>>(),
        [(1, GridColor::Material(255)), (3, GridColor::Material(3))]
    );
    card.frames.clear();
    card.width = 256;
    card.height = 1;
    card.rgba_frames = vec![(0..=255).flat_map(|v| [v, 0, 0, 255]).collect()];
    assert!(!card.try_encode_grid_palette());
    card.rgba_frames[0][3] = 0;
    assert!(card.try_encode_grid_palette());
    let new_color = GridColor::Rgba([1, 2, 3, 4]);
    let small = VoxletLimits {
        max_uncompressed_bytes: 1023,
        ..limits
    };
    assert!(card.set_grid_color(0, 2, new_color, &small).is_err());
    assert!(card.is_indexed_palette());
    card.set_grid_color(0, 2, new_color, &limits).unwrap();
    assert_eq!(card.grid_color(0, 2), Some(new_color));
    assert_eq!(
        card.grid_color(0, 255),
        Some(GridColor::Rgba([255, 0, 0, 255]))
    );
    assert_eq!(card.codec_name(), "rgba8");
}
