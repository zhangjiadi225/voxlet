use image::{Rgba, RgbaImage};
use voxlet_compiler::pipelines::sprite::{
    parse_clip_specs,
    regions::{
        plan::{Boundary, PlanOptions},
        Group, Options,
    },
};

#[test]
fn transparent_gutters_and_forced_cells_report_different_source_ids() {
    let mut sheet = RgbaImage::new(16, 8);
    for y in [1, 5] {
        for x in [1, 5, 9, 13] {
            sheet.put_pixel(x, y, Rgba([255, 0, 0, 255]));
            sheet.put_pixel(x + 1, y + 1, Rgba([255, 0, 0, 255]));
        }
    }
    let plan = PlanOptions::default().analyze(&sheet).unwrap();
    assert_eq!(plan.grid, [4, 2]);
    assert_eq!(plan.grid_candidates.unwrap(), [vec![1, 2, 4], vec![1, 2]]);
    assert_eq!(plan.cells[5].rect, [4, 4, 4, 4]);
    assert!(matches!(plan.cells[4].starts_clip, Some(Boundary::Row)));
    let clips = parse_clip_specs(plan.clips.as_ref().unwrap()).unwrap();
    assert_eq!(clips.len(), 2);
    assert_eq!(clips[0].end_frame_incl, 3);
    assert_eq!(clips[1].start_frame, 4);
    assert_eq!(clips[1].end_frame_incl, 7);
    assert!(plan.region_options.is_none(), "no inferred timing");
    let forced = PlanOptions {
        grid: Some([1, 1]),
        ..Default::default()
    }
    .analyze(&sheet)
    .unwrap();
    assert!(forced.grid_candidates.is_none());
    assert_eq!(forced.cells.len(), 1);
    assert_ne!(forced.source_id, plan.source_id);
    let old = Options::default().analyze(&sheet).unwrap();
    assert_eq!(forced.source_id, old.source_id);
}

#[test]
fn a_vertical_strip_is_one_clip_until_a_blank_separator() {
    let mut sheet = RgbaImage::new(4, 16);
    for y in [1, 5, 13] {
        sheet.put_pixel(1, y, Rgba([1, 1, 1, 255]));
    }
    let options = PlanOptions {
        grid: Some([1, 4]),
        ..Default::default()
    };
    let split = options.analyze(&sheet).unwrap();
    assert_eq!(split.clips.as_deref(), Some("clip_0:0-1,clip_1:3-3"));
    assert!(matches!(
        split.cells[3].starts_clip,
        Some(Boundary::AfterBlank)
    ));
    sheet.put_pixel(1, 9, Rgba([1, 1, 1, 255]));
    let continuous = PlanOptions::default().analyze(&sheet).unwrap();
    assert_eq!(continuous.grid, [1, 4]);
    assert_eq!(continuous.clips.as_deref(), Some("clip_0:0-3"));
}

#[test]
fn outline_merges_adjacent_colors_preserves_holes_and_skips_empty_cells() {
    let mut sheet = RgbaImage::from_pixel(15, 4, Rgba([17, 42, 64, 0]));
    for x in [0, 1, 2, 4] {
        sheet.put_pixel(x, 3, Rgba([x as u8, 31, 50, 1]));
    }
    sheet.put_pixel(12, 1, Rgba([20, 42, 64, 255]));
    let options = PlanOptions {
        grid: Some([3, 1]),
        group: Group::Rgba,
        include_runs: true,
        frame_ms: Some(90),
        ..Default::default()
    };
    let plan = options.analyze(&sheet).unwrap();
    let mask = plan.cells[0].silhouette.as_ref().unwrap();
    assert_eq!(mask.bounds, [0, 3, 5, 1]);
    assert_eq!(mask.bottom, [2, 4]);
    assert!(mask.touches_bottom);
    assert_eq!(mask.bottom_spans, 2);
    assert_eq!(mask.runs.as_deref().unwrap(), &[[3, 0, 3], [3, 4, 5]]);
    assert!(plan.cells[1].silhouette.is_none());
    assert!(matches!(
        plan.cells[2].starts_clip,
        Some(Boundary::AfterBlank)
    ));
    assert_eq!(plan.clips.as_deref(), Some("clip_0:0-0,clip_1:2-2"));
    let confirmed = plan.region_options.unwrap().analyze(&sheet).unwrap();
    assert!(confirmed.candidate.is_some());
    let compact = PlanOptions {
        include_runs: false,
        ..options
    }
    .analyze(&sheet)
    .unwrap();
    let compact = compact.cells[0].silhouette.as_ref().unwrap();
    assert!(compact.runs.is_none());
    assert_eq!(compact.bottom, mask.bottom);
}

#[test]
fn confirmed_seed_follows_whole_region_and_round_trips_through_regions() {
    let mut sheet = RgbaImage::new(18, 6);
    for (i, x) in [2, 4, 1].into_iter().enumerate() {
        let left = i as u32 * 6;
        sheet.put_pixel(left, 0, Rgba([4, 5, 6, 255]));
        sheet.put_pixel(left + x, 2, Rgba([92, 24, 179, 255]));
        sheet.put_pixel(left + x + 1, 2, Rgba([92, 24, 179, 80]));
    }
    let plan = PlanOptions {
        grid: Some([3, 1]),
        seed: Some([3, 2]),
        frame_ms: Some(80),
        ..Default::default()
    }
    .analyze(&sheet)
    .unwrap();
    let track = plan.track.unwrap();
    assert_eq!(track.points, [[3, 2], [5, 2], [2, 2]]);
    assert!(track.lost_at.is_none());
    let opts: Options =
        serde_json::from_value(serde_json::to_value(plan.region_options.unwrap()).unwrap())
            .unwrap();
    let doc = opts.analyze(&sheet).unwrap().candidate.unwrap();
    assert_eq!(doc.parts.len(), 2);
    assert_eq!(doc.actions["sequence"].beats_ms, [0, 80, 160, 240]);
    let voxlet_compiler::entity::SourceMap::Pixels { frames } =
        doc.encode("pixels").unwrap().decode().unwrap().locations
    else {
        panic!()
    };
    for (i, point) in track.points.iter().enumerate() {
        assert_eq!(frames[i + 1].parts["tracked"].pivot, point.map(f32::from));
    }
    sheet.put_pixel(9, 1, Rgba([4, 5, 6, 255]));
    assert!(opts.analyze(&sheet).unwrap_err().contains("stale"));
}

#[test]
fn repeated_or_lost_markers_never_produce_a_confirmable_track() {
    let mut sheet = RgbaImage::new(12, 4);
    let dot = Rgba([33, 44, 55, 255]);
    sheet.put_pixel(1, 2, dot);
    sheet.put_pixel(9, 2, dot);
    let options = PlanOptions {
        grid: Some([3, 1]),
        seed: Some([1, 2]),
        frame_ms: Some(80),
        ..Default::default()
    };
    for extra in [false, true] {
        if extra {
            sheet.put_pixel(5, 2, dot);
            sheet.put_pixel(7, 2, dot);
        }
        let plan = options.analyze(&sheet).unwrap();
        let track = plan.track.unwrap();
        assert_eq!(track.lost_at, Some(1));
        assert_eq!(track.points, [[1, 2]]);
        assert!(plan.region_options.is_none());
    }
    assert!(PlanOptions {
        seed: Some([0, 0]),
        ..options
    }
    .analyze(&sheet)
    .is_err());
}

#[test]
fn empty_sheet_and_limits_fail_closed_without_an_editable_guess() {
    let mut options = PlanOptions::default();
    let sheet = RgbaImage::new(4, 4);
    let plan = options.analyze(&sheet).unwrap();
    assert_eq!(plan.grid, [1, 1]);
    assert!(plan.clips.is_none());
    assert!(plan.region_options.is_none());
    assert!(options.from_hex([u32::MAX, u32::MAX], "").is_err());
    assert!(options.dimensions([8192, 8192]).is_err());
    options.grid = Some([3, 1]);
    assert!(options.analyze(&sheet).is_err());
    options.grid = Some([2, 1]);
    for ms in [0, 1, u32::MAX] {
        options.frame_ms = Some(ms);
        assert!(options.analyze(&sheet).is_err());
    }
}
