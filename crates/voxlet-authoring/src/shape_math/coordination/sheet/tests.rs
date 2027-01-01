use super::*;
use crate::shape_math::{expand, Task};
use serde_json::json;
use voxlet_compiler::{entity::AUTHORING_VERSION, pipelines::sprite::parts::PngTile};
mod alignment;
mod layer;
mod projection;

fn no_projection(id: &str, _: u32) -> Result<([f64; 2], [f64; 2]), String> {
    Err(format!("unexpected projection request {id}"))
}

fn no_layer(
    id: &str,
    _: u32,
    _: &warp::Drawing,
) -> Result<(pose::LayerMap, pose::LayerMap), String> {
    Err(format!("unexpected layer projection {id}"))
}

impl Prepared {
    fn evaluate(&self, values: &[f32]) -> Result<Vec<[f64; 2]>, String> {
        self.diagnostics(values, &no_projection)
            .map(|report| report.anchors)
    }
}

fn piece(id: &str, x: f32) -> Piece {
    serde_json::from_value(json!({
        "id": id,
        "mesh": {
            "positions": [[x,8], [x + 2.,8], [x,10]],
            "triangles": [[0,1,2]],
            "handles": [],
            "anchors": [{"id": id, "source": [x,8]}]
        }
    }))
    .unwrap()
}

fn sheet(pieces: Vec<Piece>) -> Group {
    Group {
        canvas: "plan".into(),
        size: [32, 32],
        pieces,
        seams: vec![],
    }
}

fn shift(factors: &[&str], dx: f64) -> Control {
    Control {
        vertices: vec![0],
        factors: factors.iter().map(|s| s.to_string()).collect(),
        translate: [dx, 0.],
        rotate_deg: 0.,
        pivot: None,
    }
}

#[test]
fn controls_compose_in_order_on_the_same_vertex_across_overlapping_meshes() {
    let mut a = piece("a", 8.);
    a.controls = vec![
        shift(&["lift", "fold"], 2.),
        Control {
            rotate_deg: 90.,
            pivot: Some([8., 8.]),
            ..shift(&["turn"], 0.)
        },
        shift(&["fold", "fold"], 2.),
    ];
    let mut b = piece("b", 8.);
    b.mesh.handles.push(warp::Handle {
        vertex: 0,
        target: [9., 8.],
    });
    b.controls.push(shift(&["lift"], -1.));
    let group = sheet(vec![a, b]);
    let axes = ["lift", "fold", "turn", "other"].map(String::from);
    let bound = prepare(&group, &axes, None).unwrap();
    assert_eq!(bound.ids(), ["a", "b"]);
    assert_eq!(bound.used(), ["lift", "fold", "turn"]);
    assert!(bound.work() > 0);
    assert_eq!(bound.drawing_work(), 0);
    let values = [1., 0.5, 1., 0.];
    assert_eq!(bound.evaluate(&values).unwrap(), [[8.5, 9.], [8., 8.]]);
    let proposal = bound
        .proposal(&values, None, &no_projection, &no_layer)
        .unwrap();
    assert_eq!(proposal.warps.len(), 2);
    assert_eq!(proposal.warps["a"].registered_canvas, Some(group.size));
    assert_eq!(proposal.warps["b"].handles.len(), 1);
    assert_eq!(proposal.warps["a"].handles[0].target, [8.5, 9.]);
    assert!(bound.evaluate(&values[..3]).is_err());
    assert!(bound.evaluate(&[1., 1., f32::NAN, 0.]).is_err());
}

fn joint() -> Group {
    let mut g = sheet(vec![piece("a", 4.), piece("b", 12.), piece("c", 20.)]);
    g.seams.push(
        serde_json::from_value(json!({
            "id":"hinge", "points":[
                {"piece":"a","vertex":0,"weight":3},
                {"piece":"b","vertex":0},
                {"piece":"c","vertex":0,"weight":0}
            ]
        }))
        .unwrap(),
    );
    g
}

#[test]
fn zero_strength_observes_the_natural_gap_when_other_vertices_drive_both_pieces() {
    let mut g = sheet(vec![piece("a", 8.), piece("b", 8.)]);
    for (piece, dx) in g.pieces.iter_mut().zip([1., -1.]) {
        piece.controls.push(Control {
            vertices: vec![1],
            ..shift(&["slide"], dx)
        });
    }
    let axes = ["slide".into()];
    let independent = prepare(&g, &axes, None).unwrap();
    let reference = independent.evaluate(&[1.]).unwrap();
    assert_eq!(reference, [[9., 8.], [7., 8.]]);
    g.seams.push(
        serde_json::from_value(json!({
            "id":"gap","strength":0,
            "points":[{"piece":"a","vertex":0},{"piece":"b","vertex":0}]
        }))
        .unwrap(),
    );
    let observed = prepare(&g, &axes, None).unwrap();
    let Diagnostics {
        anchors: points,
        seams,
        pieces,
    } = observed.diagnostics(&[1.], &no_projection).unwrap();
    assert_eq!(points, reference);
    assert!(pieces["a"].independent.is_some());
    assert!(!pieces["a"].warning());
    assert_eq!(seams[0].pre_join_gap_px, 2.);
    assert_eq!(seams[0].max_adjustment_px, 0.);
    assert_eq!(seams[0].max_gap_px, 2.);
    for mesh in observed
        .proposal(&[1.], None, &no_projection, &no_layer)
        .unwrap()
        .warps
        .values()
    {
        assert_eq!(mesh.handles.len(), 1);
        assert_eq!(mesh.handles[0].vertex, 1);
    }
    for strength in [0.5, 1.] {
        g.seams[0].strength = strength;
        let joined = prepare(&g, &axes, None).unwrap();
        assert!(joined.work() > independent.work());
        let Diagnostics {
            anchors: points,
            seams,
            ..
        } = joined.diagnostics(&[1.], &no_projection).unwrap();
        assert_eq!(points, [[9. - strength, 8.], [7. + strength, 8.]]);
        assert_eq!(seams[0].pre_join_gap_px, 2.);
        assert_eq!(seams[0].max_adjustment_px, strength);
        assert_eq!(seams[0].max_gap_px, 2. * (1. - strength));
    }
}

#[test]
fn static_island_rest_reference_is_released_when_its_seam_takes_over() {
    let mut panel = piece("panel", 4.);
    panel
        .mesh
        .positions
        .extend([[16., 8.], [18., 8.], [16., 10.]]);
    panel.mesh.triangles.push([3, 4, 5]);
    panel.mesh.anchors.push(warp::Anchor {
        id: "seat".into(),
        source: [18., 8.],
    });
    panel.controls.push(Control {
        vertices: vec![1],
        ..shift(&["slide"], 1.)
    });
    let mut g = sheet(vec![panel, piece("strap", 20.)]);
    g.seams = serde_json::from_value(json!([
        {"id":"observe","strength":0,
         "points":[{"piece":"panel","vertex":0},{"piece":"strap","vertex":1}]},
        {"id":"join",
         "points":[{"piece":"panel","vertex":3},{"piece":"strap","vertex":0}]}
    ]))
    .unwrap();
    let bound = prepare(&g, &["slide".into()], None).unwrap();
    // Both panel islands are solved twice. The strap is solved once.
    assert_eq!(bound.component_count(), 5);
    let Diagnostics {
        anchors: points,
        seams,
        ..
    } = bound.diagnostics(&[1.], &no_projection).unwrap();
    assert_eq!(points, [[5., 8.], [20., 8.], [18., 8.]]);
    assert_eq!(seams[0].pre_join_gap_px, 17.);
    assert_eq!(seams[0].max_gap_px, 15.);
    assert_eq!(seams[1].pre_join_gap_px, 4.);
    assert_eq!(seams[1].max_adjustment_px, 2.);
    assert_eq!(seams[1].max_gap_px, 0.);
}

#[test]
fn weighted_multiway_joint_and_soft_gap_use_the_solved_positions() {
    let mut g = joint();
    let hard = prepare(&g, &[], None).unwrap();
    let Diagnostics {
        anchors: points,
        seams: report,
        ..
    } = hard.diagnostics(&[], &no_projection).unwrap();
    assert_eq!(points, [[6., 8.]; 3]);
    assert_eq!(report[0].id, "hinge");
    assert_eq!(report[0].pre_join_gap_px, 16.);
    assert_eq!(report[0].max_adjustment_px, 14.);
    assert_eq!(report[0].max_gap_px, 0.);
    assert_eq!(
        hard.proposal(&[], None, &no_projection, &no_layer)
            .unwrap()
            .seams[0]
            .max_gap_px,
        0.
    );
    g.seams[0].strength = 0.5;
    let soft = prepare(&g, &[], None).unwrap();
    assert_eq!(soft.evaluate(&[]).unwrap(), [[5., 8.], [9., 8.], [13., 8.]]);
    let report = soft.proposal(&[], None, &no_projection, &no_layer).unwrap();
    assert_eq!(report.seams[0].pre_join_gap_px, 16.);
    assert_eq!(report.seams[0].max_adjustment_px, 7.);
    assert_eq!(report.seams[0].max_gap_px, 8.);
    g.seams[0].points[1].weight = 0.;
    g.seams[0].strength = 1.;
    g.pieces[0].controls.push(shift(&["slide"], 0.3));
    let fixed = prepare(&g, &["slide".into()], None).unwrap();
    assert_eq!(
        fixed.evaluate(&[1.]).unwrap(),
        [[f64::from(4.3_f32), 8.]; 3]
    );
}

#[test]
fn a_subpixel_request_still_costs_adjustment_when_rounding_hides_the_gap() {
    let mut g = joint();
    g.pieces = vec![piece("a", 8.), piece("b", 8.), piece("c", 8.)];
    g.pieces[0].controls.push(shift(&["fine"], 1e-8));
    let bound = prepare(&g, &["fine".into()], None).unwrap();
    let seams = bound.diagnostics(&[1.], &no_projection).unwrap().seams;
    assert!(seams[0].pre_join_gap_px > 0.);
    assert_eq!(seams[0].max_adjustment_px, seams[0].pre_join_gap_px);
    assert_eq!(seams[0].max_gap_px, 0.);
}

#[test]
fn interior_anchors_rotate_with_the_mesh_and_path_guards_still_apply() {
    let mut p = piece("plate", 8.);
    p.mesh.anchors[0].source = [8.5, 8.5];
    p.mesh.require_linear_orientation = true;
    p.controls.push(Control {
        vertices: vec![0, 1, 2],
        rotate_deg: 90.,
        pivot: Some([8., 8.]),
        ..shift(&["angle"], 0.)
    });
    let bound = prepare(&sheet(vec![p]), &["angle".into()], None).unwrap();
    assert_eq!(bound.evaluate(&[1.]).unwrap(), [[7.5, 8.5]]);
    // Linear interpolation to the 180 degree pose collapses at its midpoint.
    assert!(bound.evaluate(&[2.]).is_err());
}

#[test]
fn collapse_between_positive_endpoints_is_reported_without_changing_the_contact_policy() {
    let mut p = piece("plate", 8.);
    p.mesh.linear_contact = Some(warp::ContactPolicy::Report);
    p.controls.push(Control {
        vertices: vec![0, 1, 2],
        rotate_deg: 180.,
        pivot: Some([9., 9.]),
        ..shift(&["angle"], 0.)
    });
    let axes = ["angle".into()];
    let mut g = sheet(vec![p]);
    let bound = prepare(&g, &axes, None).unwrap();
    let rest = bound.diagnostics(&[0.], &no_projection).unwrap();
    assert!(!rest.pieces["plate"].warning());
    let result = bound.diagnostics(&[1.], &no_projection).unwrap();
    let piece = &result.pieces["plate"];
    assert!(piece.warning());
    let witness = &piece.solved.worst_linear_triangle;
    assert_eq!(witness.triangle, 0);
    assert_eq!(witness.area_ratio, 0.);
    assert_eq!(witness.t, 0.5);
    assert_eq!(witness.final_area_ratio, 1.);
    let proposal = bound
        .proposal(&[1.], None, &no_projection, &no_layer)
        .unwrap();
    let detail = serde_json::to_value(&proposal.pieces["plate"]).unwrap();
    assert_eq!(detail["linear_contact"]["status"], "orientation_lost");
    assert_eq!(detail["worst_linear_triangle"]["t"], 0.5);

    g.pieces[0].mesh.linear_contact = None;
    let unchecked = prepare(&g, &axes, None)
        .unwrap()
        .diagnostics(&[1.], &no_projection)
        .unwrap();
    assert!(unchecked.pieces["plate"].warning());
    assert!(unchecked.pieces["plate"].solved.linear_contact.is_none());
    g.pieces[0].mesh.linear_contact = Some(warp::ContactPolicy::Reject);
    let strict = prepare(&g, &axes, None).unwrap();
    assert!(strict.diagnostics(&[1.], &no_projection).is_err());
    assert!(strict
        .proposal(&[1.], None, &no_projection, &no_layer)
        .is_err());
}

#[test]
fn ambiguous_correspondences_and_invalid_samples_are_rejected() {
    let mut g = joint();
    let mut duplicate = g.seams[0].clone();
    duplicate.id = "second".into();
    g.seams.push(duplicate);
    assert!(prepare(&g, &[], None).is_err());
    g.seams.truncate(1);
    g.pieces[0].mesh.registered_canvas = Some([16, 16]);
    assert!(prepare(&g, &[], None).is_err());
    g.pieces[0].mesh.registered_canvas = None;
    g.pieces[1].mesh.anchors[0].id = "a".into();
    assert!(prepare(&g, &[], None).is_err());
    g.pieces[1].mesh.anchors[0].id = "b".into();
    g.pieces[0].controls.push(shift(&["slide"], 100.));
    assert!(prepare(&g, &[], None).is_err());
    let bound = prepare(&g, &["slide".into()], None).unwrap();
    assert!(bound.evaluate(&[1.]).is_err());
    assert!(bound
        .proposal(&[1.], None, &no_projection, &no_layer)
        .is_err());
    assert!(bound.evaluate(&[0.]).is_ok());
}

fn drawings() -> (Group, Document) {
    let tile = PngTile::from_rgba(1, 1, &[255, 128, 32, 255], [8, 8]).unwrap();
    let doc = serde_json::from_value(json!({
        "schema_version":AUTHORING_VERSION, "entity_id":"hinge",
        "parts":{"base":{"role":"base"},"plate":{"role":"plate"}},
        "actions":{"move":{"beats_ms":[0,100,200],"looped":true}},
        "representations":{"flat":{"kind":"pixels","canvas":[32,32],
            "live":{"tiles":{"old":tile},"layers":[
                {"part":"base","pivot":[8,8],"frames":["old"]},
                {"part":"plate","pivot":[8,8],"frames":["old"]}
            ]}
        }}
    }))
    .unwrap();
    let mut g = sheet(vec![piece("base", 8.), piece("plate", 8.)]);
    for p in &mut g.pieces {
        p.mesh.drawing = Some(warp::Drawing {
            rep: "flat".into(),
            part: p.id.clone(),
            action: "move".into(),
            beat: 0,
            expected_tile: "old".into(),
            tile: format!("{}_new", p.id),
        });
    }
    g.pieces[0].mesh.handles.push(warp::Handle {
        vertex: 0,
        target: [8., 8.],
    });
    g.pieces[1].controls.push(shift(&["slide"], 1.));
    (g, doc)
}

#[test]
fn only_changed_drawings_enter_the_existing_trial_and_loop_beats_cannot_collide() {
    let (mut g, doc) = drawings();
    g.pieces[1].mesh.drawing.as_mut().unwrap().beat = 2;
    let axes = ["slide".into()];
    assert!(prepare(&g, &axes, None).is_err());
    let bound = prepare(&g, &axes, Some(&doc)).unwrap();
    assert_eq!(bound.drawing_keys().len(), 2);
    assert!(bound.drawing_work() >= 2 * 32 * 32);
    assert!(bound
        .proposal(&[0.], Some(&doc), &no_projection, &no_layer)
        .unwrap()
        .warps
        .is_empty());
    let mut proposal = bound
        .proposal(&[1.], Some(&doc), &no_projection, &no_layer)
        .unwrap();
    assert_eq!(proposal.unchanged, ["base"]);
    let detail = serde_json::to_value(&proposal.drawings["plate"]).unwrap();
    assert_eq!(detail["rep"], "flat");
    assert_eq!(detail["part"], "plate");
    assert_eq!(detail["action"], "move");
    assert_eq!(detail["beat"], 2);
    assert_eq!(detail["sampled_beat"], 0);
    assert_eq!(detail["linked_beats"], json!([0, 2]));
    assert!(!proposal.drawings["base"].changed);
    assert!(proposal.drawings["plate"].changed);
    assert_eq!(proposal.warps.len(), 1);
    let input = proposal.warps.remove("plate").unwrap();
    let expansion = expand(&doc, "revision", &[Task::Warp { input }]).unwrap();
    assert_eq!(expansion.changes.len(), 1);
    assert_eq!(expansion.summary[0]["beats"], json!([0, 2]));

    let d = g.pieces[1].mesh.drawing.as_mut().unwrap();
    d.part = "base".into();
    assert!(prepare(&g, &axes, Some(&doc)).is_err());
}
