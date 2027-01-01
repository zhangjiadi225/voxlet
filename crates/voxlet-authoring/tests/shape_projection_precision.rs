use voxlet_authoring::shape_math::multiview;

fn orthogonal_rows(target: [f32; 3], v_px: f64, half_width: f64) -> multiview::Request {
    let mut request = multiview::example();
    for view in &mut request.views {
        view.landmarks.clear();
        view.camera.target = target;
        view.camera.ortho_height = 16.;
    }
    let slice = &mut request.sections[0];
    slice.z = f64::from(target[2]) + (128. - v_px) / 16.;
    for row in &mut slice.rows {
        row.v_px = v_px;
        row.foreground_px = vec![[128. - half_width, 128. + half_width]];
    }
    request
}

#[test]
fn rounding_z_must_not_move_a_station_to_another_image_row() {
    // Above 2^20 adjacent f32 coordinates are two pixels apart. A one-pixel
    // increment rounds back to the origin, whereas two pixels survive.
    let solve = |v| {
        multiview::solve(&orthogonal_rows([0., 0., 1_048_576.], v, 16.))
            .unwrap()
            .sections
            .remove(0)
    };
    let lost = solve(127.);
    assert_eq!(lost.status, "outer_bound");
    assert!(!lost.loft_row_valid);
    assert!((lost.loft_row_error_px - 1.).abs() < 1e-6);
    assert!(lost.patches[0].loft_station.is_none());
    let smooth = lost.ellipse.unwrap();
    assert_eq!(smooth.status, "station_precision_limited");
    assert!(smooth.loft_station.is_none());
    let exact = solve(126.);
    assert!(exact.loft_row_valid);
    assert!(exact.patches[0].loft_station.is_some());
    assert!(exact.ellipse.unwrap().loft_station.is_some());
}

#[test]
fn the_sum_of_a_representable_center_and_radius_can_round_into_background() {
    // Both x and 15/16 are exact inputs. At x=2^20 the positive tip
    // rounds to x+1, moving the measured right edge from 143 to 144 px.
    let solve = |x| {
        multiview::solve(&orthogonal_rows([x, 0., 0.], 128., 15.))
            .unwrap()
            .sections
            .remove(0)
    };
    let far = solve(1_048_576.);
    assert_eq!(far.status, "outer_bound");
    assert!(far.loft_row_valid);
    assert!(far.patches[0].loft_station.is_none());
    let smooth = far.ellipse.unwrap();
    assert!(smooth.max_endpoint_error_px.unwrap() < 1e-4);
    assert_eq!(smooth.status, "station_precision_limited");
    assert!(smooth.loft_station.is_none());
    assert!(solve(0.).ellipse.unwrap().loft_station.is_some());
}

#[test]
fn turn_accumulation_must_not_manufacture_stereo_depth() {
    let mut request = multiview::example();
    request.sections.clear();
    // Two different horizontal labels in the very same camera cannot
    // be reconciled by using an arbitrarily large depth.
    request.views[1].camera.yaw_deg = 360. * 1024.;
    assert!(multiview::solve(&request).unwrap_err().contains("yaw_deg"));
    request.views[1].camera.yaw_deg = -360.;
    let output = multiview::solve(&request).unwrap();
    assert_eq!(output.landmarks["pin"].status, "conflict");
    assert!(output.landmarks["pin"].position.is_none());
}
