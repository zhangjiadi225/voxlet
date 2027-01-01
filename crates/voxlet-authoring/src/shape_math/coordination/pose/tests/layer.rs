use super::{assembly, axes, prepare, Group, Worlds};
use crate::shape_math::warp::Drawing;
use glam::DVec2;
use serde_json::json;

fn layer() -> (Group, Drawing) {
    let group = serde_json::from_value(json!({
        "rep":"art","action":"cycle","canvas":"front",
        "camera":{"size":[64,64],"yaw_deg":0,"pitch_deg":0,"target":[0,0,16],
                  "ortho_height":32,"pixel_snap":false},
        "markers":{"end":{"part":"arm","anchor":"end"}}
    }))
    .unwrap();
    let drawing = Drawing {
        rep: "art".into(),
        part: "arm".into(),
        action: "cycle".into(),
        beat: 1,
        expected_tile: "dot".into(),
        tile: "stamp".into(),
    };
    (group, drawing)
}

#[test]
fn inverse_layer_tracks_a_parent_once_and_matches_the_replayed_anchor() {
    let doc = assembly();
    let product = doc.encode("art").unwrap().decode().unwrap();
    let mut worlds = Worlds::default();
    let (g, d) = layer();
    let mut pose = prepare(&g, &axes(), &doc, &product, &[0, 200], &mut worlds).unwrap();
    let before = pose.layer_map(0, None, &mut worlds, &doc, &d).unwrap();
    let q = [1., 0., 0., 0.];
    let after = pose.layer_map(1, Some(&q), &mut worlds, &doc, &d).unwrap();
    // Source canvas is 32x32. The camera samples twice its authored density.
    let source = DVec2::new(24., 16.);
    assert!(before.project(source).distance(DVec2::new(48., 32.)) < 1e-4);
    let projected = after.project(source);
    assert!(projected.distance(DVec2::new(32., 48.)) < 1e-4);
    let observed = pose.observe(1, Some(&q), &mut worlds).unwrap();
    let [x, y, _] = observed.points["end"].unwrap();
    assert!(projected.distance(DVec2::new(x, y)) < 1e-4);
    assert!(after.unproject(projected).distance(source) < 1e-9);
    // Only the added two screen pixels should enter the local drawing.
    let shifted = after.unproject(projected + DVec2::new(0., 2.));
    assert!(shifted.distance(DVec2::new(25., 16.)) < 1e-4);
}

#[test]
fn inverse_layer_requires_the_target_key_even_when_a_tile_is_shared() {
    let doc = assembly();
    let product = doc.compile("art").unwrap();
    let mut worlds = Worlds::default();
    let (g, mut d) = layer();
    let pose = prepare(
        &g,
        &axes(),
        &doc,
        &product,
        &[0, 200, 225, 400],
        &mut worlds,
    )
    .unwrap();
    let q = [0.; 4];
    assert!(pose.layer_map(2, None, &mut worlds, &doc, &d).is_ok());
    for i in [0, 2, 3] {
        assert!(pose.layer_map(i, Some(&q), &mut worlds, &doc, &d).is_err());
    }
    d.beat = 2;
    let seam = pose.layer_map(3, Some(&q), &mut worlds, &doc, &d).unwrap();
    assert_eq!(serde_json::to_value(&seam).unwrap()["sampled_beat"], 0);
    d.expected_tile = "stale".into();
    assert!(pose.layer_map(0, None, &mut worlds, &doc, &d).is_err());
}

#[test]
fn raw_live_projection_and_snapped_surface_projection_are_distinct() {
    let doc = assembly();
    let product = doc.compile("art").unwrap();
    let mut worlds = Worlds::default();
    let (mut g, d) = layer();
    let camera = g.camera.as_mut().unwrap();
    camera.pixel_snap = true;
    camera.target[0] = 0.125;
    let mut pose = prepare(&g, &axes(), &doc, &product, &[0], &mut worlds).unwrap();
    let value = pose.observe(0, None, &mut worlds).unwrap().points["end"].unwrap();
    assert!((value[0] - 47.75).abs() < 1e-4);
    assert!(pose
        .layer_map(0, None, &mut worlds, &doc, &d)
        .unwrap_err()
        .contains("pixel_snap"));
    let snapped = super::Camera::new(g.camera.as_ref().unwrap(), false).unwrap();
    assert_eq!(
        snapped.projection.project(glam::DVec3::new(8., 0., 16.)).x,
        48.
    );
}

#[test]
fn nearly_edge_on_or_reversed_layers_cannot_supply_an_inverse_drawing() {
    let doc = assembly();
    let product = doc.compile("art").unwrap();
    let mut worlds = Worlds::default();
    let (mut g, d) = layer();
    for angle in [80., 180.] {
        g.camera.as_mut().unwrap().yaw_deg = angle;
        let pose = prepare(&g, &axes(), &doc, &product, &[0], &mut worlds).unwrap();
        assert!(pose.layer_map(0, None, &mut worlds, &doc, &d).is_err());
    }
}

#[test]
fn a_registered_proposal_returns_only_the_local_offset_and_keeps_the_screen_evidence() {
    use crate::{guard::Policy, query::Query};
    let doc = assembly();
    let (mut g, d) = layer();
    g.markers.insert(
        "origin".into(),
        serde_json::from_value(json!({"part":"base"})).unwrap(),
    );
    let mut request = json!({
        "op":"shape_math","task":{"kind":"coordination","input":{
            "times_ms":[0,200,225],
            "axes":[{"name":"turn","range":[0,1],"start":1}],
            "poses":{"rig":g},
            "sheets":[{"canvas":"front","size":[64,64],"pieces":[{
                "id":"badge",
                "layer":{"pose":"rig","from_ms":0},
                "mesh":{"positions":[[28,28],[36,28],[36,36],[28,36]],
                    "triangles":[[0,1,2],[0,2,3]],"handles":[],
                    "anchors":[{"id":"ink","source":[32,32]}],
                    "drawing":d
                },
                "follow":[{"vertices":[0,1,2,3],"points":["origin","end"],"from_ms":0}],
                "controls":[{"factors":["turn"],"vertices":[0,1,2,3],"translate":[0,2]}]
            }]}],
            "constraints":[{"id":"correction","measure":{"kind":"distance","points":["origin","ink"]},
                "range":[1.99,2.01],"scale":0.01}],
            "proposal_ms":200
        }}
    });
    let query: Query = serde_json::from_value(request.clone()).unwrap();
    let out = query.run(&doc, &Policy::default()).unwrap();
    let evidence = &out["evidence"];
    assert_eq!(evidence["start"]["status"], "satisfied");
    let sheet = &evidence["proposal"]["sheets"][0];
    let mesh = &sheet["warps"]["badge"];
    assert_eq!(mesh["registered_canvas"], json!([32, 32]));
    assert_eq!(sheet["layer_maps"]["badge"]["target"]["sampled_beat"], 1);
    let handles = mesh["handles"].as_array().unwrap();
    assert_eq!(handles.len(), 4);
    for (i, h) in handles.iter().enumerate() {
        let p = &mesh["positions"][i];
        let q = &h["target"];
        assert!((q[0].as_f64().unwrap() - p[0].as_f64().unwrap() - 1.).abs() < 1e-4);
        assert!((q[1].as_f64().unwrap() - p[1].as_f64().unwrap()).abs() < 1e-4);
    }
    request["task"]["input"]["proposal_ms"] = json!(225);
    let query: Query = serde_json::from_value(request).unwrap();
    let out = query.run(&doc, &Policy::default()).unwrap();
    assert_eq!(out["evidence"]["start"]["status"], "satisfied");
    assert!(out["evidence"]["proposal"]["blocked"].is_string());
}
