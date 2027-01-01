use super::named::{accept, bindings, groups_table, open, paint_trial, save, send};
use super::{live_doc, point};
use serde_json::{json, Value};
use voxlet_authoring::portable::Session;
use voxlet_compiler::{
    entity::{Document, Representation, REST},
    pipelines::sprite::parts::PngTile,
};

fn cell_rgb(x: u16, y: u16) -> [u8; 3] {
    [
        20 + (x as u8) * 20,
        30 + (y as u8) * 20,
        40 + ((x + y) as u8) * 10,
    ]
}

fn live_flow_raw(w: u16, h: u16) -> Value {
    let mut rgba = Vec::with_capacity(usize::from(w) * usize::from(h) * 4);
    for y in 0..h {
        for x in 0..w {
            let [r, g, b] = cell_rgb(x, y);
            rgba.extend_from_slice(&[r, g, b, 255]);
        }
    }
    let mut raw = json!(live_doc());
    raw["parts"]["face"]["locked"] = json!([]);
    let tile = PngTile::from_rgba(u32::from(w), u32::from(h), &rgba, [0, 0]).unwrap();
    let front = &mut raw["representations"]["front"];
    front["canvas"] = json!([w.max(8), h.max(8)]);
    front["live"]["tiles"] = json!({"start": tile});
    front["live"]["layers"][0]["pivot"] = json!([0, 0]);
    front["live"]["layers"][0]["sampling"] = json!("nearest");
    raw
}

fn flow_trial(
    rev: &Value,
    id: &Value,
    name: &str,
    group: &str,
    delta: [i32; 2],
    radius: u16,
) -> Value {
    json!({
        "op": "identity_trial",
        "base_revision": rev,
        "identity_id": id,
        "target": {"name": name, "group": group},
        "edit": {"kind": "flow", "drawing": {"delta": delta, "radius": radius}},
    })
}

fn draft_migration(session: &mut Session, table: &Value, base: &Value, candidate: &Value) -> Value {
    send(
        session,
        json!({
            "op": "identity_draft",
            "scope": {"kind": "bindings", "table": table},
            "base_revision": base,
            "candidate_revision": candidate,
        }),
    )
    .unwrap()["evidence"]["identity_migration"]
        .take()
}

fn export_tile(session: &mut Session, rev: &Value) -> (u32, u32, Vec<u8>) {
    let rev_str = rev.as_str().unwrap();
    let exported = session
        .execute(serde_json::from_value(json!({"op": "export", "revision": rev_str})).unwrap())
        .unwrap();
    let doc: Document =
        serde_json::from_slice(&exported.files[&format!("sources/{rev_str}.json")]).unwrap();
    let Some(Representation::Pixels(art)) = doc.representations.get("front") else {
        panic!("expected pixel representation");
    };
    let live = art.live.as_ref().unwrap();
    let (tile_id, _) = live.layers[0].editable_tile(&doc.actions, REST, 0).unwrap();
    live.tiles.get(tile_id).unwrap().rgba(art.canvas).unwrap()
}

fn sample_rgb(w: u32, rgba: &[u8], x: u32, y: u32) -> [u8; 3] {
    let i = ((y * w + x) * 4) as usize;
    [rgba[i], rgba[i + 1], rgba[i + 2]]
}

#[test]
fn drawing_flow_warps_opaque_neighbors_pins_sibling_and_supports_followup_paint() {
    let (mut session, doc, rev) = open(&live_flow_raw(9, 9));
    let table = groups_table(
        &doc,
        None,
        &[
            ("center", &[[4, 4]], &["p0_0"]),
            ("sibling", &[[7, 4]], &["p1_0"]),
        ],
    );
    let id = save(&mut session, &rev, "rest", table.clone());

    let trial = send(
        &mut session,
        flow_trial(&rev, &id, "rest", "center", [1, 0], 4),
    )
    .unwrap();
    assert_eq!(trial["trial"]["eligible"], true);

    let summary = &trial["identity_summary"];
    assert_eq!(
        (
            &summary["edit"],
            &summary["changed_particles"],
            &summary["surface_scope"],
            &summary["also_affected"],
        ),
        (
            &json!({"kind": "flow", "drawing": {"delta": [1, 0], "radius": 4}}),
            &json!(0),
            &json!("unchanged"),
            &json!([]),
        )
    );
    assert!(summary["changed_cells"].as_u64().unwrap() > 1);
    assert!(summary["flow"].get("surface").is_none());
    let draw_stats = &summary["flow"]["drawing"];
    assert!(draw_stats["followers"].as_u64().unwrap() > 0);
    assert!(draw_stats["resampled_cells"].as_u64().unwrap() > 0);
    assert_eq!(draw_stats["target_cells_after"], json!(1));

    let candidate = &trial["candidate_revision"];
    let draft = draft_migration(&mut session, &table, &rev, candidate);
    assert_eq!(draft["next_table"]["revision"], *candidate);
    let migrated = &draft["next_table"]["links"]["groups"];
    assert_eq!(migrated[0]["cells"], json!([[5, 4]]));
    assert_eq!(migrated[0]["particles"], json!([point("p0_0")]));
    assert_eq!(migrated[1]["cells"], json!([[7, 4]]));
    assert_eq!(migrated[1]["particles"], json!([point("p1_0")]));

    let accepted = accept(&mut session, &rev, &trial);
    let (accepted_rev, accepted_id) = (&accepted["revision"], &accepted["identity_id"]);
    assert_eq!(accepted_rev, candidate);
    assert_eq!(
        bindings(&mut session, accepted_rev)["bindings"]["tables"]["rest"]["links"]["groups"],
        *migrated
    );

    // Separable nearest warp keeps the 9x9 opaque silhouette, repeats [2,4] into [3,4],
    // moves core [4,4] to [5,4], and keeps sibling [7,4] and endpoints pinned.
    let (w, h, rgba) = export_tile(&mut session, accepted_rev);
    assert_eq!((w, h), (9, 9));
    assert!(rgba.as_chunks::<4>().0.iter().all(|px| px[3] == 255));
    for (dst, src) in [
        ([0, 4], [0, 4]),
        ([1, 4], [1, 4]),
        ([2, 4], [2, 4]),
        ([3, 4], [2, 4]),
        ([4, 4], [3, 4]),
        ([5, 4], [4, 4]),
        ([6, 4], [5, 4]),
        ([7, 4], [7, 4]),
        ([8, 4], [8, 4]),
        ([3, 3], [3, 3]),
        ([4, 3], [3, 3]),
        ([5, 3], [4, 3]),
        ([3, 5], [3, 5]),
        ([4, 5], [3, 5]),
        ([5, 5], [4, 5]),
    ] {
        assert_eq!(
            sample_rgb(w, &rgba, dst[0], dst[1]),
            cell_rgb(src[0], src[1]),
            "unexpected RGB at {dst:?}"
        );
    }

    // Followup paint targets the moved cell [5,4] and its preserved surface point p0_0.
    let painted_rgb = [200, 100, 50];
    let paint = send(
        &mut session,
        paint_trial(accepted_rev, accepted_id, "rest", "center", painted_rgb),
    )
    .unwrap();
    assert_eq!(paint["trial"]["eligible"], true);
    assert_eq!(
        (
            &paint["identity_summary"]["changed_cells"],
            &paint["identity_summary"]["changed_particles"],
            &paint["identity_summary"]["surface_scope"],
        ),
        (&json!(1), &json!(1), &json!("shared"))
    );
    let painted_rev = accept(&mut session, accepted_rev, &paint)["revision"].take();
    let app = send(
        &mut session,
        json!({
            "op": "identity_catalog",
            "revision": &painted_rev,
            "target": {"name": "rest", "group": "center"},
        }),
    )
    .unwrap()["appearance"]
        .take();
    assert_eq!(
        (&app["pixel_rgb"], &app["surface_rgb"]),
        (&json!(painted_rgb), &json!(painted_rgb))
    );

    let (pw, ph, prgba) = export_tile(&mut session, &painted_rev);
    assert_eq!((pw, ph), (9, 9));
    assert_eq!(sample_rgb(pw, &prgba, 5, 4), painted_rgb);
    assert_eq!(sample_rgb(pw, &prgba, 4, 4), cell_rgb(3, 4));
    assert_eq!(sample_rgb(pw, &prgba, 7, 4), cell_rgb(7, 4));
}

#[test]
fn expanded_leftmost_core_inherits_duplicated_cells_exactly() {
    let (mut session, doc, rev) = open(&live_flow_raw(5, 1));
    let table = groups_table(&doc, None, &[("left", &[[0, 0]], &["p0_0"])]);
    let id = save(&mut session, &rev, "rest", table.clone());

    let trial = send(
        &mut session,
        flow_trial(&rev, &id, "rest", "left", [1, 0], 4),
    )
    .unwrap();
    assert_eq!(trial["trial"]["eligible"], true);
    let draw_stats = &trial["identity_summary"]["flow"]["drawing"];
    assert!(draw_stats["followers"].as_u64().unwrap() > 0);
    assert!(draw_stats["resampled_cells"].as_u64().unwrap() > 0);
    assert_eq!(draw_stats["target_cells_after"], json!(2));

    let candidate = &trial["candidate_revision"];
    let draft = draft_migration(&mut session, &table, &rev, candidate);
    let migrated = &draft["next_table"]["links"]["groups"];
    assert_eq!(migrated[0]["cells"], json!([[0, 0], [1, 0]]));
    assert_eq!(migrated[0]["particles"], json!([point("p0_0")]));

    let accepted = accept(&mut session, &rev, &trial);
    let (accepted_rev, accepted_id) = (&accepted["revision"], &accepted["identity_id"]);
    assert_eq!(
        bindings(&mut session, accepted_rev)["bindings"]["tables"]["rest"]["links"]["groups"],
        *migrated
    );

    let (w, h, rgba) = export_tile(&mut session, accepted_rev);
    assert_eq!((w, h), (5, 1));
    assert!(rgba.as_chunks::<4>().0.iter().all(|px| px[3] == 255));
    for (dst_x, src_x) in [(0, 0), (1, 0), (2, 1), (3, 3), (4, 4)] {
        assert_eq!(
            sample_rgb(w, &rgba, dst_x, 0),
            cell_rgb(src_x, 0),
            "unexpected RGB at [{dst_x}, 0]"
        );
    }

    // Painting the expanded group updates both duplicated core destinations and p0_0.
    let painted_rgb = [210, 120, 30];
    let paint = send(
        &mut session,
        paint_trial(accepted_rev, accepted_id, "rest", "left", painted_rgb),
    )
    .unwrap();
    assert_eq!(
        (
            &paint["identity_summary"]["changed_cells"],
            &paint["identity_summary"]["changed_particles"],
        ),
        (&json!(2), &json!(1))
    );
    let painted_rev = accept(&mut session, accepted_rev, &paint)["revision"].take();
    let (pw, ph, prgba) = export_tile(&mut session, &painted_rev);
    assert_eq!((pw, ph), (5, 1));
    assert_eq!(sample_rgb(pw, &prgba, 0, 0), painted_rgb);
    assert_eq!(sample_rgb(pw, &prgba, 1, 0), painted_rgb);
    assert_eq!(sample_rgb(pw, &prgba, 2, 0), cell_rgb(1, 0));
}
