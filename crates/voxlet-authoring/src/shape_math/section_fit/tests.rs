use super::*;
use std::f64::consts::FRAC_1_SQRT_2;

fn diagonal(half: f64) -> Request {
    Request {
        x_range: [-1., 1.],
        depth_range: [-1., 1.],
        fit: vec![View {
            yaw_deg: 45.,
            range: [-half, half],
        }],
        holdout: vec![],
        ..example()
    }
}

#[test]
fn offset_profile_reprojects_in_the_actual_loft_frame() {
    let input = example();
    let out = solve(&input).unwrap();
    assert_eq!(out.status, "fitted");
    assert!((out.exponent.unwrap() - 4.).abs() < 1e-4);
    let [lo, hi] = out.compatible_exponents.unwrap();
    assert!(lo < 4. && 4. < hi);
    assert!(out.holdout.baseline_max_endpoint_error.unwrap() > 0.1);
    assert!(out.holdout.fitted_max_endpoint_error.unwrap() < 1e-5);
    let mut station = out.loft_station.unwrap();
    assert_eq!(station.offset, [1., -0.5]);
    let first = station.clone();
    station.id = "other".into();
    station.center[2] = 1.;
    let mesh = loft::solve(&loft::Request {
        stations: vec![first, station],
        first_axis: [1., 0., 0.],
        around: 256,
        steps: 1,
        closed: false,
        inward: false,
    })
    .unwrap();
    for view in input.fit.iter().chain(&input.holdout) {
        // Canonical +Y is away from the viewer, so the Y term is positive.
        let (s, c) = view.yaw_deg.to_radians().sin_cos();
        let span = mesh.positions[..256]
            .iter()
            .map(|&[x, y, _]| f64::from(x) * c + f64::from(y) * s)
            .fold([f64::INFINITY, f64::NEG_INFINITY], |[lo, hi], x| {
                [lo.min(x), hi.max(x)]
            });
        for (x, expected) in span.into_iter().zip(view.range) {
            assert!((x - expected).abs() <= input.endpoint_tolerance);
        }
    }
}

#[test]
fn withheld_data_never_selects_or_vetoes_the_fit() {
    let mut input = example();
    let mut original = serde_json::to_value(solve(&input).unwrap()).unwrap();
    assert_eq!(original["holdout_within_tolerance"], true);
    input.holdout.push(View {
        yaw_deg: -45.,
        range: [100., 101.],
    });
    let out = solve(&input).unwrap();
    assert_eq!(out.holdout_within_tolerance, Some(false));
    let mut changed = serde_json::to_value(out).unwrap();
    input.holdout.clear();
    let mut empty = serde_json::to_value(solve(&input).unwrap()).unwrap();
    assert!(empty["holdout_within_tolerance"].is_null());
    for v in [&mut original, &mut changed, &mut empty] {
        v.as_object_mut().unwrap().remove("holdout");
        v.as_object_mut()
            .unwrap()
            .remove("loft_control_holdout_max_error");
        v.as_object_mut()
            .unwrap()
            .remove("holdout_within_tolerance");
    }
    assert_eq!(original, changed);
    assert_eq!(original, empty);
}

#[test]
fn holdout_is_checked_again_after_rounding_the_exported_controls() {
    let mut input = diagonal(1.1892071217001223);
    let h = 1.1624971899420555;
    input.holdout.push(View {
        yaw_deg: 30.,
        range: [-h, h],
    });
    input.endpoint_tolerance = 1e-8;
    let out = solve(&input).unwrap();
    assert_eq!(out.status, "fitted");
    assert!(out.holdout.fitted_max_endpoint_error.unwrap() < 1e-8);
    assert!(out.loft_control_holdout_max_error.unwrap() > 1e-8);
    assert_eq!(out.holdout_within_tolerance, Some(false));
}

#[test]
fn absent_or_uninformative_angles_keep_the_whole_interval() {
    let mut input = diagonal(1.);
    input.holdout = example().holdout;
    for views in [
        vec![],
        vec![View {
            yaw_deg: 1e-9,
            range: [-1., 1.],
        }],
    ] {
        input.fit = views;
        let out = solve(&input).unwrap();
        assert_eq!(out.status, "underconstrained");
        assert_eq!(out.compatible_exponents, Some(input.exponent_range));
        assert!(out.exponent.is_none() && out.loft_station.is_none());
        assert!(out.holdout.fitted_max_endpoint_error.is_none());
    }
}

#[test]
fn width_alone_cannot_certify_a_shifted_silhouette() {
    let mut input = example();
    input.fit[0].range = input.fit[0].range.map(|x| x + 0.25);
    let out = solve(&input).unwrap();
    let residual = out.fit.views[0].fitted.as_ref().unwrap();
    assert_eq!(out.status, "center_mismatch");
    assert!(residual.width_error.abs() < 1e-12);
    assert!((residual.center_error + 0.25).abs() < 1e-5);
    assert!(residual.endpoint_error.iter().all(|&x| x < -0.24));
    assert!(out.compatible_exponents.is_none() && out.loft_station.is_none());
    assert!(out.holdout.fitted_max_endpoint_error.unwrap() <= input.endpoint_tolerance);
    assert!(out.holdout_within_tolerance.is_none());
}

#[test]
fn distinguishes_unreachable_width_from_inconsistent_views() {
    for h in [0.5, 2.] {
        let out = solve(&diagonal(h)).unwrap();
        assert_eq!(out.status, "outside_width_range");
        assert!(out.loft_station.is_none());
    }
    let mut input = diagonal(0.8);
    input.fit.push(View {
        yaw_deg: -45.,
        range: [-1.2, 1.2],
    });
    let out = solve(&input).unwrap();
    assert_eq!(out.status, "conflicting_views");
    assert!((out.exponent.unwrap() - 2.).abs() < 1e-12);
    assert!((out.fit.fitted_max_endpoint_error.unwrap() - 0.2).abs() < 1e-12);
    assert!(out.loft_station.is_none());
    input.endpoint_tolerance = 0.201;
    let out = solve(&input).unwrap();
    let [lo, hi] = out.compatible_exponents.unwrap();
    assert!(lo < 2. && hi > 2. && hi - lo < 0.02);
    assert!(out.loft_station.is_some());
}

#[test]
fn a_shift_leaves_less_endpoint_tolerance_for_width() {
    let mut input = diagonal(1.);
    input.fit[0].range = [-1.05, 1.35];
    input.exponent_range = [1., 2.];
    input.endpoint_tolerance = 0.25;
    let out = solve(&input).unwrap();
    // At p=2 the best possible half-width error is 0.20. The center is
    // shifted by 0.15, leaving only 0.10 in the budget for this view.
    assert_eq!(out.status, "outside_width_range");
    assert!((out.fit.fitted_max_endpoint_error.unwrap() - 0.35).abs() < 1e-12);
    assert!(out.loft_station.is_none());
}

#[test]
fn diamond_limit_and_broad_exponent_ranges_are_supported() {
    for (half, expected) in [(FRAC_1_SQRT_2, 1.), (1., 2.)] {
        let mut input = diagonal(half);
        input.exponent_range = [1., f64::from(f32::MAX)];
        let out = solve(&input).unwrap();
        assert!((out.exponent.unwrap() - expected).abs() < 1e-12);
        assert!(out.loft_station.is_some());
    }
}

#[test]
fn fitting_in_f64_does_not_certify_collapsed_f32_controls() {
    let mut input = diagonal(1.);
    let x = 67_108_864.;
    input.x_range = [x - 1., x + 1.];
    input.fit[0].range = [x * FRAC_1_SQRT_2 - 1., x * FRAC_1_SQRT_2 + 1.];
    let out = solve(&input).unwrap();
    assert_eq!(out.status, "station_precision_limited");
    assert!(out.compatible_exponents.is_some() && out.loft_station.is_none());

    let p = 2.00000005;
    let mut narrow = diagonal(2_f64.powf(0.5 - 1. / p));
    narrow.exponent_range = [p - 1e-8, p + 1e-8];
    narrow.endpoint_tolerance = 1e-12;
    let out = solve(&narrow).unwrap();
    assert_eq!(out.status, "station_precision_limited");
    assert!(out.loft_station.is_none());
}

#[test]
fn rejects_bad_observations_and_reused_view_lines() {
    for angle in [0., -90., 45., -135., 225., f64::NAN] {
        let mut input = example();
        input.holdout[0].yaw_deg = angle;
        assert!(solve(&input).is_err());
    }
    let mut wrap = example();
    wrap.fit[0].yaw_deg = -1e-14;
    wrap.holdout[0].yaw_deg = 1e-14;
    assert!(solve(&wrap).is_err());
    for range in [[0., 0.], [1., -1.], [0., f64::INFINITY], [f64::NAN, 1.]] {
        let mut input = example();
        input.fit[0].range = range;
        assert!(solve(&input).is_err());
        input = example();
        input.depth_range = range;
        assert!(solve(&input).is_err());
    }
    let mut input = example();
    input.exponent_range = [0.8, 4.];
    assert!(solve(&input).is_err());
    input = example();
    input.endpoint_tolerance = -1.;
    assert!(solve(&input).is_err());
    input = example();
    input.fit = vec![input.fit[0]; 4097];
    assert!(solve(&input).unwrap_err().contains("4096"));
}
