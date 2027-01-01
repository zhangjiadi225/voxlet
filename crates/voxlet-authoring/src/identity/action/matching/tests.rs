use super::*;
use voxlet_compiler::entity::SourceDrawing;
use voxlet_format::VoxletLimits;

const RED: [u8; 4] = [255, 0, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];
const GREEN: [u8; 4] = [0, 255, 0, 255];

fn budget() -> usize {
    VoxletLimits::default().max_uncompressed_bytes
}

fn drawing(
    frame: usize,
    tile: Option<&str>,
    width: usize,
    height: usize,
    painted: &[(usize, usize, [u8; 4])],
) -> SourceDrawing {
    let mut pixels = vec![[0, 0, 0, 0]; width * height];
    for &(x, y, rgba) in painted {
        pixels[y * width + x] = rgba;
    }
    SourceDrawing {
        frame,
        tile: tile.map(str::to_owned),
        width,
        height,
        pixels,
    }
}

#[test]
fn shared_frame_returns_zero_offset() {
    let mut remaining = budget();
    let src = drawing(2, None, 4, 4, &[(1, 1, RED), (2, 1, BLUE)]);
    let dst = drawing(2, None, 4, 4, &[(1, 1, RED), (2, 1, BLUE)]);
    assert_eq!(
        locate(&src, &dst, &[[1, 1], [2, 1]], &mut remaining),
        Ok(Ok(("shared_frame", [0, 0])))
    );
}

#[test]
fn shared_tile_returns_zero_offset() {
    let mut remaining = budget();
    let src = drawing(0, Some("shared_t"), 4, 4, &[(1, 1, RED), (2, 1, BLUE)]);
    let dst = drawing(4, Some("shared_t"), 4, 4, &[(1, 1, RED), (2, 1, BLUE)]);
    assert_eq!(
        locate(&src, &dst, &[[1, 1], [2, 1]], &mut remaining),
        Ok(Ok(("shared_tile", [0, 0])))
    );
}

#[test]
fn unique_patch_handles_ragged_dimensions() {
    let initial = budget();
    let mut remaining = initial;
    let src = drawing(0, None, 3, 5, &[(1, 2, RED), (1, 3, BLUE)]);
    let dst = drawing(1, None, 7, 2, &[(5, 0, RED), (5, 1, BLUE)]);

    assert_eq!(
        locate(&src, &dst, &[[1, 2], [1, 3]], &mut remaining),
        Ok(Ok(("unique_patch", [4, -2])))
    );
    assert!(remaining < initial);
}

#[test]
fn unique_patch_translation_near_boundary_is_exact() {
    let mut remaining = budget();
    let top_left = drawing(0, None, 4, 4, &[(0, 0, RED), (1, 0, BLUE)]);
    let bottom_right = drawing(1, None, 5, 4, &[(3, 3, RED), (4, 3, BLUE)]);

    // Out-of-bounds halo cells match in-bounds transparent cells in both directions.
    assert_eq!(
        locate(&top_left, &bottom_right, &[[0, 0], [1, 0]], &mut remaining),
        Ok(Ok(("unique_patch", [3, 3])))
    );
    assert_eq!(
        locate(&bottom_right, &top_left, &[[3, 3], [4, 3]], &mut remaining),
        Ok(Ok(("unique_patch", [-3, -3])))
    );
}

#[test]
fn unique_patch_enforces_chebyshev_diagonal_halo() {
    let mut remaining = budget();
    let src = drawing(0, None, 5, 5, &[(1, 1, RED), (2, 1, BLUE)]);
    // Diagonal neighbor (1, 1) is in the 1-cell Chebyshev halo of (2, 2).
    let dst = drawing(1, None, 5, 5, &[(2, 2, RED), (3, 2, BLUE), (1, 1, GREEN)]);

    assert_eq!(
        locate(&src, &dst, &[[1, 1], [2, 1]], &mut remaining),
        Ok(Err("no_match"))
    );
}

#[test]
fn unique_patch_is_alpha_sensitive_and_normalizes_transparent_context() {
    let mut remaining = budget();
    let semi_blue = [0, 0, 255, 128];
    let dirty_clear = [99, 88, 77, 0];

    let src = drawing(0, None, 5, 5, &[(1, 1, RED), (2, 1, semi_blue)]);
    let dst_wrong_alpha = drawing(1, None, 5, 5, &[(2, 2, RED), (3, 2, BLUE)]);
    assert_eq!(
        locate(&src, &dst_wrong_alpha, &[[1, 1], [2, 1]], &mut remaining),
        Ok(Err("no_match"))
    );

    let dst_exact = drawing(
        2,
        None,
        5,
        5,
        &[(2, 2, RED), (3, 2, semi_blue), (1, 1, dirty_clear)],
    );
    assert_eq!(
        locate(&src, &dst_exact, &[[1, 1], [2, 1]], &mut remaining),
        Ok(Ok(("unique_patch", [1, 1])))
    );
}

#[test]
fn insufficient_context_rejects_weak_motifs() {
    let mut remaining = budget();

    let single = drawing(0, None, 4, 4, &[(1, 1, RED)]);
    let dst_single = drawing(1, None, 4, 4, &[(2, 2, RED)]);
    assert_eq!(
        locate(&single, &dst_single, &[[1, 1]], &mut remaining),
        Ok(Err("insufficient_context"))
    );

    let monochrome = drawing(0, None, 4, 4, &[(1, 1, RED), (2, 1, RED)]);
    let dst_mono = drawing(1, None, 4, 4, &[(1, 2, RED), (2, 2, RED)]);
    assert_eq!(
        locate(&monochrome, &dst_mono, &[[1, 1], [2, 1]], &mut remaining),
        Ok(Err("insufficient_context"))
    );

    let empty = drawing(0, None, 4, 4, &[]);
    let dst_empty = drawing(1, None, 4, 4, &[]);
    assert_eq!(
        locate(&empty, &dst_empty, &[[1, 1], [2, 1]], &mut remaining),
        Ok(Err("insufficient_context"))
    );
}

#[test]
fn repeated_motif_on_source_only_rejects_ambiguous() {
    let mut remaining = budget();
    let src = drawing(
        0,
        None,
        8,
        4,
        &[(1, 1, RED), (2, 1, BLUE), (5, 1, RED), (6, 1, BLUE)],
    );
    let dst = drawing(1, None, 8, 4, &[(3, 2, RED), (4, 2, BLUE)]);

    assert_eq!(
        locate(&src, &dst, &[[1, 1], [2, 1]], &mut remaining),
        Ok(Err("ambiguous"))
    );
}

#[test]
fn repeated_motif_on_dest_rejects_ambiguous() {
    let mut remaining = budget();
    let src = drawing(0, None, 8, 4, &[(1, 1, RED), (2, 1, BLUE)]);
    let dst = drawing(
        1,
        None,
        8,
        4,
        &[(1, 1, RED), (2, 1, BLUE), (5, 2, RED), (6, 2, BLUE)],
    );

    assert_eq!(
        locate(&src, &dst, &[[1, 1], [2, 1]], &mut remaining),
        Ok(Err("ambiguous"))
    );
}

#[test]
fn absent_motif_returns_no_match() {
    let mut remaining = budget();
    let src = drawing(0, None, 5, 5, &[(1, 1, RED), (2, 1, BLUE)]);
    let dst = drawing(1, None, 5, 5, &[(1, 1, RED), (2, 1, GREEN)]);

    assert_eq!(
        locate(&src, &dst, &[[1, 1], [2, 1]], &mut remaining),
        Ok(Err("no_match"))
    );
}

#[test]
fn exhausted_budget_returns_err() {
    let src = drawing(0, None, 8, 8, &[(1, 1, RED), (2, 1, BLUE)]);
    let dst = drawing(1, None, 8, 8, &[(4, 4, RED), (5, 4, BLUE)]);
    let mut remaining = 1;

    assert!(locate(&src, &dst, &[[1, 1], [2, 1]], &mut remaining).is_err());
}

#[test]
fn distant_sparse_cells_and_large_dest_avoid_huge_allocation() {
    let mut remaining = budget();
    let src = drawing(0, None, 512, 512, &[(1, 1, RED), (500, 500, BLUE)]);
    let dst = drawing(1, None, 512, 512, &[(5, 6, RED), (504, 505, BLUE)]);
    assert_eq!(
        locate(&src, &dst, &[[1, 1], [500, 500]], &mut remaining),
        Ok(Ok(("unique_patch", [4, 5])))
    );

    let small_src = drawing(0, None, 4, 4, &[(1, 1, RED), (2, 1, BLUE)]);
    let large_dst = drawing(1, None, 1024, 1024, &[]);
    let mut tight = 128;
    assert!(locate(&small_src, &large_dst, &[[1, 1], [2, 1]], &mut tight).is_err());
}
