use super::*;
use glam::{DVec2, Vec2};
use pose::LayerMap;

fn registration() -> Layer {
    Layer {
        pose: "rig".into(),
        from_ms: 40,
    }
}

fn projected() -> (Group, Document) {
    let (mut g, doc) = drawings();
    g.pieces.remove(0);
    // The drawing is 32x32. Measurements are on a larger, zoomed camera.
    g.size = [64, 64];
    let plate = &mut g.pieces[0];
    plate.layer = Some(registration());
    plate.mesh.positions = vec![[18., 20.], [22., 20.], [18., 24.]];
    plate.mesh.anchors[0].source = [18., 20.];
    plate.controls[0].translate = [2., 0.];
    plate.follow = serde_json::from_value(json!([
        {"vertices":[0], "points":["origin"], "from_ms":40}
    ]))
    .unwrap();
    (g, doc)
}

fn motion(_: &str, _: u32) -> Result<([f64; 2], [f64; 2]), String> {
    Ok(([18., 20.], [24., 20.]))
}

fn maps(id: &str, time: u32, drawing: &warp::Drawing) -> Result<(LayerMap, LayerMap), String> {
    assert_eq!((id, time, drawing.part.as_str()), ("rig", 40, "plate"));
    Ok((
        LayerMap::test_affine([2., 4.], [2., 0.], [0., 2.]),
        LayerMap::test_affine([8., 4.], [2., 0.], [0., 2.]),
    ))
}

#[test]
fn inverse_projection_removes_parent_motion_and_pins_the_whole_local_solution() {
    let (g, doc) = projected();
    let bound = prepare(&g, &["slide".into()], Some(&doc)).unwrap();
    let search = bound.diagnostics(&[1.], &motion).unwrap();
    assert_eq!(search.anchors, [[26., 20.]]);
    let same = bound.proposal(&[0.], Some(&doc), &motion, &maps).unwrap();
    assert!(same.warps.is_empty());
    assert_eq!(same.unchanged, ["plate"]);
    assert_eq!(same.layer_maps["plate"].max_reprojection_px, 0.);

    let mut moved = bound.proposal(&[1.], Some(&doc), &motion, &maps).unwrap();
    let mesh = moved.warps.remove("plate").unwrap();
    assert_eq!(mesh.registered_canvas, Some([32, 32]));
    assert_eq!(mesh.positions, [[8., 8.], [10., 8.], [8., 10.]]);
    assert_eq!(mesh.anchors[0].source, [8., 8.]);
    assert_eq!(mesh.handles.len(), 3);
    for (i, h) in mesh.handles.iter().enumerate() {
        let [x, y] = mesh.positions[i];
        assert_eq!(h.vertex, i);
        assert_eq!(h.target, [x + 1., y]);
    }
    assert_eq!(moved.layer_maps["plate"].max_reprojection_px, 0.);
    assert_eq!(moved.pieces["plate"].follow[0].target_px, [[24., 20.]]);
    let expansion = expand(&doc, "revision", &[Task::Warp { input: mesh }]).unwrap();
    assert_eq!(expansion.changes.len(), 1);
}

#[test]
fn a_projected_edge_midpoint_stays_in_the_drawing_after_inverse_rounding() {
    let (mut g, doc) = projected();
    let plate = &mut g.pieces[0];
    plate.follow.clear();
    plate.mesh.positions = vec![[19., 19.], [33., 19.], [19., 33.]];
    plate.mesh.anchors[0].source = [26., 26.];
    plate.controls[0].translate = [3., 0.];
    let scale = LayerMap::test_affine([0., 0.], [3., 0.], [0., 3.]);
    let result = prepare(&g, &["slide".into()], Some(&doc))
        .unwrap()
        .proposal(&[1.], Some(&doc), &no_projection, &|_, _, _| {
            Ok((scale.clone(), scale.clone()))
        })
        .unwrap();
    let input = &result.warps["plate"];
    let triangle = input.triangles[0].map(|v| Vec2::from(input.positions[v]).as_dvec2());
    let direct = Vec2::splat(26. / 3.).as_dvec2();
    assert!(warp::weights(triangle, direct).is_none());
    let chosen = Vec2::from(input.anchors[0].source).as_dvec2();
    assert!(warp::weights(triangle, chosen).is_some());
    let actual = warp::solve_document(input, &doc).unwrap();
    let solved = DVec2::from(actual.anchors[0].position);
    let tolerance = 8. * f64::from(f32::EPSILON) * 64.;
    assert!(scale.project(chosen).distance(DVec2::splat(26.)) <= tolerance);
    assert!(scale.project(solved).distance(DVec2::new(29., 26.)) <= tolerance);
    assert!(result.layer_maps["plate"].max_reprojection_px <= tolerance);
}

#[test]
fn an_unrepresentable_anchor_blocks_a_proposal_even_when_every_vertex_is_exact() {
    let (mut g, doc) = projected();
    let plate = &mut g.pieces[0];
    plate.follow.clear();
    plate.mesh.positions = vec![[0., 0.], [2., 0.], [0., 2.]];
    plate.mesh.anchors[0].source = [1.0001, 0.5];
    let zoom = LayerMap::test_affine([-8192., -8192.], [1024., 0.], [0., 1024.]);
    let error = prepare(&g, &["slide".into()], Some(&doc))
        .unwrap()
        .proposal(&[0.], Some(&doc), &no_projection, &|_, _, _| {
            Ok((zoom.clone(), zoom.clone()))
        })
        .unwrap_err();
    assert!(
        error.contains("anchor") && error.contains("reprojection"),
        "{error}"
    );
}

#[test]
fn a_small_source_rounding_error_cannot_be_amplified_past_the_target_limit() {
    let (mut g, doc) = projected();
    let plate = &mut g.pieces[0];
    plate.follow.clear();
    plate.mesh.positions = vec![[8., 8.], [8.125, 8.], [8., 8.125]];
    plate.mesh.anchors[0].source = [8.0625, 8.];
    plate.controls = serde_json::from_value(json!([
        {"vertices":[1],"factors":["slide"],"translate":[39.875,0]},
        {"vertices":[2],"factors":["slide"],"translate":[0,39.875]}
    ]))
    .unwrap();
    let zoom = LayerMap::test_affine([-72., -72.], [10., 0.], [0., 10.]);
    // [8, 8.0125] spans 13107 representable steps in the drawing after
    // rounding. Neither middle neighbor projects within tolerance when
    // that edge is stretched to 40 px, although both pass at rest.
    let bound = prepare(&g, &["slide".into()], Some(&doc)).unwrap();
    assert_eq!(bound.evaluate(&[1.]).unwrap(), [[28., 8.]]);
    let error = bound
        .proposal(&[1.], Some(&doc), &no_projection, &|_, _, _| {
            Ok((zoom.clone(), zoom.clone()))
        })
        .unwrap_err();
    assert!(
        error.contains("anchor") && error.contains("reprojection"),
        "{error}"
    );
}

#[test]
fn one_screen_seam_can_have_two_different_local_endpoints() {
    let (mut g, doc) = drawings();
    for piece in &mut g.pieces {
        piece.layer = Some(registration());
    }
    g.pieces[1].follow = serde_json::from_value(json!([
        {"vertices":[0], "points":["moving"], "from_ms":40}
    ]))
    .unwrap();
    g.seams = serde_json::from_value(json!([{
        "id":"join","points":[{"piece":"base","vertex":0},{"piece":"plate","vertex":0}]
    }]))
    .unwrap();
    let bound = prepare(&g, &["slide".into()], Some(&doc)).unwrap();
    let translate = |x| LayerMap::test_affine([x, 0.], [1., 0.], [0., 1.]);
    let report = bound
        .proposal(
            &[0.],
            Some(&doc),
            &|_, _| Ok(([8., 8.], [12., 8.])),
            &|_, _, d| {
                Ok((
                    translate(0.),
                    translate(if d.part == "plate" { 4. } else { 0. }),
                ))
            },
        )
        .unwrap();
    assert_eq!(report.seams[0].pre_join_gap_px, 4.);
    assert_eq!(report.seams[0].max_gap_px, 0.);
    assert_eq!(report.seams[0].max_adjustment_px, 2.);
    assert_eq!(report.warps["base"].handles[0].target, [10., 8.]);
    assert_eq!(report.warps["plate"].handles[0].target, [6., 8.]);
    assert_eq!(report.layer_maps.len(), 2);
}

#[test]
fn missing_registration_blocks_only_the_drawing_and_invalid_bindings_fail_early() {
    let (mut g, doc) = projected();
    let axes = ["slide".into()];
    g.pieces[0].layer = None;
    let bound = prepare(&g, &axes, Some(&doc)).unwrap();
    assert_eq!(
        bound.diagnostics(&[0.], &motion).unwrap().anchors,
        [[24., 20.]]
    );
    assert!(bound.proposal(&[0.], Some(&doc), &motion, &maps).is_err());
    g.pieces[0].layer = Some(registration());
    g.pieces[0].follow[0].from_ms = 20;
    assert!(prepare(&g, &axes, Some(&doc)).is_err());
    g.pieces[0].follow[0].from_ms = 40;
    g.pieces[0].mesh.drawing = None;
    assert!(prepare(&g, &axes, Some(&doc)).is_err());
}

#[test]
fn a_screen_hold_can_require_a_drawing_rotation_with_a_collapsed_linear_path() {
    let (mut g, doc) = drawings();
    g.pieces.remove(0);
    g.pieces[0].layer = Some(registration());
    g.pieces[0].mesh.linear_contact = Some(warp::ContactPolicy::Report);
    let propose = |g: &Group| {
        prepare(g, &["slide".into()], Some(&doc))?.proposal(
            &[0.],
            Some(&doc),
            &no_projection,
            &|_, _, _| {
                Ok((
                    LayerMap::test_affine([0., 0.], [1., 0.], [0., 1.]),
                    LayerMap::test_affine([18., 18.], [-1., 0.], [0., -1.]),
                ))
            },
        )
    };
    let result = propose(&g).unwrap();
    assert!(!result.pieces["plate"].warning());
    let local = &result.layer_maps["plate"].local;
    assert_eq!(local.worst_linear_triangle.area_ratio, 0.);
    assert!(matches!(
        &local.linear_contact,
        Some(warp::Contact::OrientationLost { .. })
    ));
    g.pieces[0].mesh.linear_contact = Some(warp::ContactPolicy::Reject);
    assert!(propose(&g).is_err());
    g.pieces[0].mesh.linear_contact = None;
    g.pieces[0].mesh.require_linear_orientation = true;
    assert!(propose(&g).is_err());
}

#[test]
fn a_finite_inverse_still_needs_a_representable_drawing_and_subpixel_error() {
    let (g, doc) = projected();
    let bound = prepare(&g, &["slide".into()], Some(&doc)).unwrap();
    for (target, why) in [
        (
            LayerMap::test_affine([60., 0.], [1., 0.], [0., 1.]),
            "outside",
        ),
        (
            LayerMap::test_affine([-8192.0004, 0.], [1024., 0.], [0., 1.]),
            "reprojection",
        ),
    ] {
        let error = bound
            .proposal(&[0.], Some(&doc), &motion, &|id, t, d| {
                Ok((maps(id, t, d)?.0, target.clone()))
            })
            .unwrap_err();
        assert!(error.contains(why), "{error}");
    }
}
