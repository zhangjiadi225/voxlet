use crate::named::{accept, bindings, groups_table, open, save, send};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use voxlet_authoring::portable::Session;
use voxlet_compiler::{
    entity::{Document, REST},
    pipelines::sprite::parts::PngTile,
};

const MOTIF_SEED: [[u16; 2]; 4] = [[1, 1], [2, 1], [1, 2], [2, 2]];
const MOTIF_MOVED: [[u16; 2]; 4] = [[3, 2], [4, 2], [3, 3], [4, 3]];

struct LiveCase<'a> {
    group: &'a str,
    seed: &'a [[u16; 2]],
    points: &'a [&'a str],
    dest: &'a [[u16; 2]],
    method: &'a str,
    offset: [i32; 2],
}

fn motif_tile(w: u32, h: u32, origin: [u16; 2], [ox, oy]: [u32; 2], alpha: Option<u8>) -> PngTile {
    let mut rgba = [10u8, 20, 30, 255].repeat((w * h) as usize);
    let pixels = [
        ([ox, oy], [200, 40, 60, 255]),
        ([ox + 1, oy], [40, 200, 60, 200]),
        ([ox, oy + 1], [60, 40, 200, alpha.unwrap_or(128)]),
        ([ox + 1, oy + 1], [220, 180, 30, 255]),
    ];
    for ([x, y], color) in pixels {
        let i = ((y * w + x) * 4) as usize;
        rgba[i..i + 4].copy_from_slice(&color);
    }
    PngTile::from_rgba(w, h, &rgba, origin).unwrap()
}

fn two_tile_live_doc(second_alpha: Option<u8>) -> Value {
    let mut raw = json!(crate::live_doc());
    let start = motif_tile(4, 4, [1, 1], [1, 1], None);
    let moved = motif_tile(6, 6, [2, 2], [3, 2], second_alpha);
    raw["representations"]["front"]["live"]["tiles"] = json!({"start": start, "moved": moved});
    raw["representations"]["front"]["live"]["layers"][0]["frames"] = json!(["start", "moved"]);
    raw["representations"]["front"]["live"]["layers"][0]["keys"] =
        json!({"pulse": [{"frame": 0}, {"frame": 1}, {"frame": 0}]});
    raw
}

fn export_doc(session: &mut Session, rev: &Value) -> Document {
    let out = session
        .execute(serde_json::from_value(json!({"op": "export", "revision": rev})).unwrap())
        .unwrap();
    serde_json::from_slice(&out.files[&format!("sources/{}.json", rev.as_str().unwrap())]).unwrap()
}

fn cells_rgba(doc: &Document, action: &str, beat: usize, cells: &[[u16; 2]]) -> Vec<[u8; 4]> {
    doc.source_cells("front", "face", action, beat, cells)
        .unwrap()
        .1
}

fn saved_cells(out: &Value, slot: &str, group: &str) -> BTreeSet<[u16; 2]> {
    let groups = out["bindings"]["tables"][slot]["links"]["groups"]
        .as_array()
        .unwrap();
    let entry = groups.iter().find(|g| g["id"] == group).unwrap();
    serde_json::from_value::<Vec<[u16; 2]>>(entry["cells"].clone())
        .unwrap()
        .into_iter()
        .collect()
}

fn open_and_match(
    raw: &Value,
    group: &str,
    cells: &[[u16; 2]],
    points: &[&str],
) -> (Session, Document, Value, Value, Value, Value) {
    let (mut session, doc, rev) = open(raw);
    let id = save(
        &mut session,
        &rev,
        "rest",
        groups_table(&doc, None, &[(group, cells, points)]),
    );
    let before = bindings(&mut session, &rev);
    let matching = json!({"identity_id": &id, "target": {"name": "rest", "group": group},
        "destinations": [{"name": "pulse1", "action": "pulse", "beat": 1}]});
    let report = send(
        &mut session,
        json!({"op": "identity_match", "revision": &rev, "matching": &matching}),
    )
    .unwrap();
    assert_eq!(bindings(&mut session, &rev), before);
    (session, doc, rev, id, matching, report)
}

fn open_match_and_link(raw: &Value, c: &LiveCase<'_>) -> (Session, Document, Value, Value, Value) {
    let (mut session, doc, rev, id, matching, report) =
        open_and_match(raw, c.group, c.seed, c.points);
    assert_eq!(
        (
            &report["entity_id"],
            &report["revision"],
            &report["identity_id"],
            &report["target"],
            &report["ready"]
        ),
        (
            &json!("tile"),
            &rev,
            &id,
            &json!({"name": "rest", "group": c.group}),
            &json!(true)
        )
    );
    assert!(report["match_id"].is_string());
    assert_eq!(
        report["matches"],
        json!([{"name": "pulse1", "action": "pulse", "beat": 1, "group": c.group,
            "method": c.method, "offset": c.offset}])
    );
    let members = json!([{"name": "pulse1", "group": c.group}]);
    assert_eq!(report["members"], members);

    let linked = send(
        &mut session,
        json!({"op": "identity_link", "base_revision": &rev, "matching": &matching,
            "match_id": &report["match_id"]}),
    )
    .unwrap();
    let id2 = linked["identity_id"].clone();
    assert_eq!(linked["revision"], rev);
    assert!(id2.is_string() && id2 != id);
    assert_eq!(linked["bindings"]["previous_id"], id);
    assert_eq!(bindings(&mut session, &rev), linked);
    assert_eq!(linked["bindings"]["tables"]["pulse1"]["action"], "pulse");
    assert_eq!(linked["bindings"]["tables"]["pulse1"]["beat"], 1);
    assert_eq!(
        saved_cells(&linked, "pulse1", c.group),
        c.dest.iter().copied().collect()
    );

    // Source document stays untouched and matched cells carry the exact seed RGBA.
    let exported = export_doc(&mut session, &rev);
    assert_eq!(exported.revision().unwrap(), rev.as_str().unwrap());
    assert_eq!(
        cells_rgba(&exported, "pulse", 1, c.dest),
        cells_rgba(&doc, REST, 0, c.seed)
    );
    (session, doc, rev, id2, members)
}

fn relay_trial(
    session: &mut Session,
    rev: &Value,
    id: &Value,
    group: &str,
    members: &Value,
    rgb: [u8; 3],
) -> Value {
    let relay = send(
        session,
        json!({"op": "identity_trial", "base_revision": rev, "identity_id": id,
            "target": {"name": "rest", "group": group},
            "edit": {"kind": "relay", "members": members, "rgb": rgb}}),
    )
    .unwrap();
    assert_eq!(relay["trial"]["eligible"], true);
    relay
}

fn assert_unready_no_write(
    raw: &Value,
    group: &str,
    cells: &[[u16; 2]],
    points: &[&str],
    reason: &str,
) {
    let (mut session, _, rev, _, matching, report) = open_and_match(raw, group, cells, points);
    let before = bindings(&mut session, &rev);
    assert_eq!(
        (
            &report["ready"],
            &report["members"],
            &report["matches"][0]["reason"]
        ),
        (&json!(false), &json!([]), &json!(reason))
    );
    assert!(report["matches"][0].get("method").is_none());
    let link = json!({"op": "identity_link", "base_revision": &rev, "matching": &matching,
        "match_id": &report["match_id"]});
    assert!(send(&mut session, link).is_err());
    assert_eq!(bindings(&mut session, &rev), before);
    assert_eq!(
        export_doc(&mut session, &rev).revision().unwrap(),
        rev.as_str().unwrap()
    );
}

#[test]
fn live_shared_tile_under_different_frame_and_pose_preserves_local_cells() {
    let mut raw = json!(crate::live_doc());
    // Beat 1 references the same live tile through a distinct frame index and rotated pose.
    raw["representations"]["solid"]["nodes"]["face"]["axis"] = json!([0, 1, 0]);
    raw["actions"]["pulse"]["angles_deg"] = json!({"face": [0.0, 25.0, 0.0]});
    raw["representations"]["front"]["live"]["layers"][0]["frames"] = json!(["start", "start"]);
    raw["representations"]["front"]["live"]["layers"][0]["keys"] =
        json!({"pulse": [{"frame": 0}, {"frame": 1}, {"frame": 0}]});

    let seed = [[0, 0], [1, 0]];
    let (mut session, _, rev, id2, members) = open_match_and_link(
        &raw,
        &LiveCase {
            group: "mark",
            seed: &seed,
            points: &["p0_0", "p1_0"],
            dest: &seed,
            method: "shared_tile",
            offset: [0, 0],
        },
    );
    // Linking leaves no draft and produces a ready relay member.
    relay_trial(&mut session, &rev, &id2, "mark", &members, [30, 60, 90]);
}

#[test]
fn live_independent_tile_different_origin_and_moved_motif_matches_unique_patch() {
    let (mut session, doc, rev, id2, members) = open_match_and_link(
        &two_tile_live_doc(None),
        &LiveCase {
            group: "patch",
            seed: &MOTIF_SEED,
            points: &["p0_0", "p1_0", "p0_1"],
            dest: &MOTIF_MOVED,
            method: "unique_patch",
            offset: [2, 1],
        },
    );
    // Relay through the linked target updates both live tiles while preserving alpha.
    let relay = relay_trial(&mut session, &rev, &id2, "patch", &members, [50, 90, 140]);
    let accepted = accept(&mut session, &rev, &relay);
    let doc2 = export_doc(&mut session, &accepted["revision"]);
    let recolored = [
        [50, 90, 140, 255],
        [50, 90, 140, 200],
        [50, 90, 140, 128],
        [50, 90, 140, 255],
    ];
    assert_eq!(cells_rgba(&doc2, REST, 0, &MOTIF_SEED), recolored);
    assert_eq!(cells_rgba(&doc2, "pulse", 1, &MOTIF_MOVED), recolored);
    assert_eq!(
        cells_rgba(&doc2, "pulse", 0, &MOTIF_SEED),
        cells_rgba(&doc, REST, 0, &MOTIF_SEED)
    );
}

#[test]
fn live_hidden_frame_and_changed_alpha_fail_without_writing() {
    let mut hidden_raw = json!(crate::live_doc());
    hidden_raw["representations"]["front"]["live"]["layers"][0]["keys"] = json!({
        "pulse": [{"frame": 0, "hidden": false}, {"frame": 0, "hidden": true}, {"frame": 0, "hidden": false}]
    });
    assert_unready_no_write(
        &hidden_raw,
        "mark",
        &[[0, 0], [1, 0]],
        &["p0_0", "p1_0"],
        "hidden",
    );
    assert_unready_no_write(
        &two_tile_live_doc(Some(255)),
        "patch",
        &MOTIF_SEED,
        &["p0_0", "p1_0", "p0_1"],
        "no_match",
    );
}
