use super::*;

fn following(points: &[&str]) -> Group {
    let mut plate = piece("plate", 8.);
    plate.follow.push(
        serde_json::from_value(json!({
            "vertices":[0,1,2], "points":points, "from_ms":40
        }))
        .unwrap(),
    );
    sheet(vec![plate])
}

#[test]
fn transported_handle_uses_its_authored_offset_then_controls_then_seams() {
    let mut g = following(&["origin"]);
    let p = &mut g.pieces[0];
    p.follow[0].vertices = vec![0];
    p.follow[0].max_residual_px = Some(1.);
    p.mesh.handles.push(warp::Handle {
        vertex: 0,
        target: [9., 8.],
    });
    p.controls.push(Control {
        rotate_deg: 90.,
        pivot: Some([12., 10.]),
        ..shift(&["turn"], 0.)
    });
    g.pieces.push(piece("strap", 16.));
    g.seams.push(
        serde_json::from_value(json!({
            "id":"join","strength":0.5,
            "points":[{"piece":"plate","vertex":0},{"piece":"strap","vertex":0}]
        }))
        .unwrap(),
    );
    let axes = ["turn".into()];
    let bound = prepare(&g, &axes, None).unwrap();
    let project = |id: &str, time: u32| {
        assert_eq!((id, time), ("origin", 40));
        Ok::<_, String>(([8., 8.], [12., 10.]))
    };
    // A one-pixel offset moves to [13,10], rotates to [12,11], then moves
    // halfway to [14,9.5] when the two sheets meet.
    let report = bound.diagnostics(&[1.], &project).unwrap();
    assert_eq!(report.anchors, [[13., 10.25], [15., 8.75]]);
    let transfer = &report.pieces["plate"].follow[0];
    assert_eq!(transfer.mode, "translation");
    assert_eq!(transfer.max_residual_px, 1.);
    let proposal = bound.proposal(&[1.], None, &project, &no_layer).unwrap();
    assert_eq!(proposal.warps["plate"].handles.len(), 1);
    assert_eq!(proposal.warps["plate"].handles[0].target, [13., 10.25]);
    g.pieces[0].follow[0].max_residual_px = Some(0.5);
    assert!(prepare(&g, &axes, None)
        .unwrap()
        .diagnostics(&[1.], &project)
        .is_err());
}

#[test]
fn two_points_recover_rotation_and_scale_and_three_preserve_shear() {
    let project = |id: &str, _: u32| match id {
        "o" => Ok(([8., 8.], [12., 12.])),
        "turn" => Ok(([10., 8.], [12., 16.])),
        "x" => Ok(([10., 8.], [16., 12.])),
        "y" => Ok(([8., 10.], [14., 14.])),
        _ => Err(String::from("unknown projection")),
    };
    let spin = prepare(&following(&["o", "turn"]), &[], None).unwrap();
    let proposal = spin.proposal(&[], None, &project, &no_layer).unwrap();
    let mesh = &proposal.warps["plate"];
    assert_eq!(mesh.handles[1].target, [12., 16.]);
    assert_eq!(mesh.handles[2].target, [8., 12.]);
    let evidence = &proposal.pieces["plate"].follow[0];
    assert_eq!(evidence.mode, "similarity");
    assert_eq!(evidence.gain, 2.);
    assert_eq!(evidence.min_gain, 2.);
    assert_eq!(evidence.max_transported_residual_px, 4.);

    let skew = prepare(&following(&["o", "x", "y"]), &[], None).unwrap();
    let proposal = skew.proposal(&[], None, &project, &no_layer).unwrap();
    let mesh = &proposal.warps["plate"];
    assert_eq!(mesh.handles[1].target, [16., 12.]);
    assert_eq!(mesh.handles[2].target, [14., 14.]);
    let evidence = &proposal.pieces["plate"].follow[0];
    assert_eq!(evidence.mode, "affine");
    assert!((evidence.gain * evidence.min_gain - 2.).abs() < 1e-12);
}

#[test]
fn unsafe_projections_do_not_silently_fall_back_to_rest_or_translation() {
    let project = |id: &str, _: u32| match id {
        "o" => Ok(([8., 8.], [8., 8.])),
        "x" => Ok(([10., 8.], [10., 8.])),
        "source_flat" => Ok(([10., 8. + 1e-8], [8., 10.])),
        "target_flat" => Ok(([8., 10.], [10., 8. + 1e-8])),
        "flip" => Ok(([8., 10.], [8., 6.])),
        "explode" => Ok(([9., 8.], [14., 8.])),
        "short" => Ok(([8. + 1e-9, 8.], [9., 8.])),
        "outside" => Ok(([8., 8.], [33., 8.])),
        _ => Err(String::from("uncovered projection")),
    };
    for bad in ["source_flat", "target_flat", "flip"] {
        let bound = prepare(&following(&["o", "x", bad]), &[], None).unwrap();
        assert!(bound.diagnostics(&[], &project).is_err());
    }
    for bad in ["explode", "short", "missing", "outside"] {
        let mut g = following(&["o", bad]);
        // Gain must be checked even if the actual transported offset is zero.
        g.pieces[0].follow[0].vertices = vec![0];
        assert!(prepare(&g, &[], None)
            .unwrap()
            .proposal(&[], None, &project, &no_layer)
            .is_err());
    }
}

#[test]
fn a_vertex_accepts_only_one_follow_frame_and_points_are_distinct() {
    assert!(prepare(&following(&["o", "o"]), &[], None).is_err());
    let mut g = following(&["o"]);
    let duplicate = g.pieces[0].follow[0].clone();
    g.pieces[0].follow.push(duplicate);
    assert!(prepare(&g, &[], None).is_err());
    g.pieces[0].follow.truncate(1);
    g.pieces[0].follow[0].max_gain = 0.;
    assert!(prepare(&g, &[], None).is_err());
}
