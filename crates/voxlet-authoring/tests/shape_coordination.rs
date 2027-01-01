//! Exercise a projected pointer on two independently editable layers.
//! The session and both exported revisions stay entirely in memory.
#[path = "shape_coordination/gauge.rs"]
mod gauge;

use serde_json::{json, Value};
use voxlet_authoring::portable::{Output, Session};
use voxlet_compiler::{
    entity::{Document, Representation},
    pipelines::sprite::parts::PngTile,
};

fn step(session: &mut Session, command: Value) -> Result<Output, String> {
    session.execute(serde_json::from_value(command).unwrap())
}

fn export(session: &mut Session, revision: &str) -> Document {
    let archive = step(session, json!({"op":"export","revision":revision})).unwrap();
    let doc: Document =
        serde_json::from_slice(&archive.files[&format!("sources/{revision}.json")]).unwrap();
    assert_eq!(doc.revision().unwrap(), revision);
    doc
}

fn ink(tile: &PngTile, canvas: [u16; 2]) -> Vec<String> {
    let (w, h, rgba) = tile.rgba(canvas).unwrap();
    assert_eq!(rgba.len(), (w * h * 4) as usize);
    rgba.chunks_exact(w as usize * 4)
        .map(|row| {
            row.as_chunks::<4>()
                .0
                .iter()
                .map(|pixel| match pixel[3] {
                    0 => '.',
                    255 => '#',
                    alpha => panic!("nearest sampling introduced alpha {alpha}"),
                })
                .collect()
        })
        .collect()
}

#[test]
fn projected_pointer_stages_only_the_rebased_drawing_on_its_own_beat() {
    check_pointer(false);
}

#[test]
fn fitting_from_neutral_without_endpoints_stages_the_same_pixels() {
    check_pointer(true);
}

fn check_pointer(fit_from_neutral: bool) {
    let source = gauge::source().to_string();
    let mut request = gauge::request();
    if fit_from_neutral {
        // Keep the authored solution strictly inside the box. No axis
        // endpoint sweep, demonstration probes, or auxiliary starts.
        let input = &mut request["task"]["input"];
        input.as_object_mut().unwrap().remove("probes");
        for a in input["axes"].as_array_mut().unwrap() {
            a["start"] = json!(0);
            a["range"][1] = json!(a["range"][1].as_f64().unwrap() * 1.2);
        }
        input["search"] = json!({"fit":128});
    }
    let mut session = Session::default();
    step(
        &mut session,
        json!({"op":"append","sequence":0,"text":source}),
    )
    .unwrap();
    let opened = step(
        &mut session,
        json!({"op":"open","policy":{"visual_review":true}}),
    )
    .unwrap();
    let base = opened.result["revision"].as_str().unwrap();
    let original = export(&mut session, base);
    request["revision"] = json!(base);
    let result = step(
        &mut session,
        json!({"op":"query","revision":base,"request":request}),
    )
    .unwrap();
    let measured = &result.result["evidence"];
    assert_eq!(measured["revision"], base);
    assert_eq!(measured["selected"]["satisfies_measured"], true);
    if fit_from_neutral {
        assert_eq!(measured["start"]["status"], "violated");
        assert_eq!(measured["coverage"]["probes"], json!({}));
        for (axis, upper) in [
            ("swing_deg", 36.),
            ("compensate", 1.2),
            ("extend", 1.2),
            ("spread", 1.2),
        ] {
            let actual = measured["selected"]["controls"][axis].as_f64().unwrap();
            assert!(actual > 0. && actual < upper);
        }
    }
    assert_eq!(measured["proposal"]["time_ms"], 200);
    let sheet = &measured["proposal"]["sheets"][0];
    assert_eq!(sheet["drawings"]["ruler"]["changed"], true);
    assert!(
        sheet["layer_maps"]["ruler"]["max_reprojection_px"]
            .as_f64()
            .unwrap()
            < 0.0001
    );
    // Feed the exact returned warp back through normal edit guards. The
    // screen-space positions and the joint packet are not drawing edits.
    let trial = step(
        &mut session,
        json!({
            "op":"shape_trial","base_revision":base,
            "tasks":[{"kind":"warp","input":sheet["warps"]["ruler"]}]
        }),
    )
    .unwrap()
    .result;
    assert_eq!(trial["requires_visual_review"], true);
    assert_eq!(trial["trial"]["generated_ops"], 1);
    assert_eq!(trial["shape_summary"][0]["beats"], json!([2]));
    let candidate = trial["candidate_revision"].as_str().unwrap();
    assert_ne!(base, candidate);
    let mut draft = export(&mut session, candidate);
    let Representation::Pixels(art) = draft.representations.get_mut("art").unwrap() else {
        panic!("expected a live pointer")
    };
    let live = art.live.as_mut().unwrap();
    let pointer = live
        .layers
        .iter_mut()
        .find(|layer| layer.part == "pointer")
        .unwrap();
    let keys = pointer.keys.get_mut("sweep").unwrap();
    let names = keys
        .iter()
        .map(|key| pointer.frames[usize::from(key.frame)].as_str())
        .collect::<Vec<_>>();
    assert_eq!(
        names,
        ["scale", "scale", "scale_extended", "scale", "scale"]
    );
    // Four screen pixels of extension at 2x density add two source pixels.
    // The far end widens by one source pixel on each side. The 6x4 solid
    // rectangle (24 texels) becomes this 8x6 trapezoid (40 texels).
    let old = &live.tiles["scale"];
    assert_eq!(old.origin, [20, 14]);
    assert_eq!(ink(old, art.canvas), ["######"; 4]);
    let next = live.tiles.remove("scale_extended").unwrap();
    assert_eq!(next.origin, [20, 13]);
    assert_eq!(
        ink(&next, art.canvas),
        ["....####", "########", "########", "########", "########", "....####"]
    );
    // Undo only the expected additions in the exported copy. Full equality
    // protects all original PNGs, anchors, pivots, tracks and other keys.
    assert_eq!(pointer.frames.pop().as_deref(), Some("scale_extended"));
    keys[2].frame = 0;
    assert_eq!(
        serde_json::to_value(draft).unwrap(),
        serde_json::to_value(&original).unwrap()
    );
    assert_eq!(
        export(&mut session, base).revision().unwrap(),
        original.revision().unwrap()
    );
    step(
        &mut session,
        json!({"op":"discard","candidate_revision":candidate}),
    )
    .unwrap();
    assert!(step(&mut session, json!({"op":"export","revision":candidate})).is_err());
    assert_eq!(export(&mut session, base).revision().unwrap(), base);
}
