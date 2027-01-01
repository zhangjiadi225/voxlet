use super::*;
use warp::Alignment::{Rigid, Similarity};

// Uniform springs make the free vertex's position depend on the global fit.
// The unperturbed corners scale by two. Moving one corner breaks the affine
// correspondence and leaves a rigid reference plus harmonic displacements.
fn panel() -> Piece {
    serde_json::from_value(json!({
        "id":"panel",
        "mesh":{
            "positions":[[1,1],[5,1],[5,5],[1,5],[2,2]],
            "triangles":[[0,1,4],[1,2,4],[2,3,4],[3,0,4]],
            "handles":[
                {"vertex":0,"target":[2,2]}, {"vertex":1,"target":[10,2]},
                {"vertex":2,"target":[10,10]}, {"vertex":3,"target":[2,10]}
            ],
            "weighting":"uniform",
            "anchors":[{"id":"probe","source":[2,2]}]
        },
        "controls":[{"vertices":[0],"factors":["nudge"],"translate":[0.001,0]}]
    }))
    .unwrap()
}

fn branch(report: &Diagnostics) -> Vec<String> {
    let mut keys = Vec::new();
    for p in report.pieces.values() {
        p.append_branch(&mut keys);
    }
    keys
}

fn samples(g: &Group) -> [Diagnostics; 2] {
    let bound = prepare(g, &["nudge".into()], None).unwrap();
    [0., 1.].map(|value| bound.diagnostics(&[value], &no_projection).unwrap())
}

#[test]
fn free_vertex_jump_is_a_branch_change_even_for_a_subpixel_handle_move() {
    let [a, b] = samples(&sheet(vec![panel()]));
    assert_eq!(a.pieces["panel"].solved.component_alignments, [Similarity]);
    assert_eq!(b.pieces["panel"].solved.component_alignments, [Rigid]);
    assert_eq!(a.anchors, [[4., 4.]]);
    assert!(b.anchors[0].iter().all(|v| (*v - 5.).abs() < 0.001));
    assert_ne!(branch(&a), branch(&b));
}

#[test]
fn a_change_in_the_independent_fit_can_affect_the_measured_gap_alone() {
    let mut strap = piece("strap", 4.);
    strap.mesh.handles.push(warp::Handle {
        vertex: 0,
        target: [4., 4.],
    });
    let mut g = sheet(vec![panel(), strap]);
    g.seams = serde_json::from_value(json!([{
        "id":"tie","points":[{"piece":"panel","vertex":4,"weight":0},{"piece":"strap","vertex":0}]
    }]))
    .unwrap();
    let [a, b] = samples(&g);
    assert_eq!(a.anchors, b.anchors);
    assert_eq!(a.seams[0].pre_join_gap_px, 0.);
    assert!(b.seams[0].pre_join_gap_px > 1.);
    assert_ne!(branch(&a), branch(&b));
    let detail = serde_json::to_value(&a.pieces["panel"]).unwrap();
    assert_eq!(
        detail["independent"]["component_alignments"],
        json!(["similarity"])
    );
    assert_eq!(detail["component_alignments"], json!(["similarity"]));
    assert!(detail.get("free_branch").is_none());
}

#[test]
fn fully_pinned_components_report_changes_without_splitting_the_branch() {
    let mut p = panel();
    p.mesh.handles.push(warp::Handle {
        vertex: 4,
        target: [4., 4.],
    });
    let [a, b] = samples(&sheet(vec![p]));
    assert_eq!(a.pieces["panel"].solved.component_alignments, [Similarity]);
    assert_eq!(b.pieces["panel"].solved.component_alignments, [Rigid]);
    assert_eq!(branch(&a), branch(&b));
}
