use crate::named::{accept, bindings, groups_table, open, save, send};
use crate::{fixture, point};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use voxlet_authoring::portable::{capabilities, Session};
use voxlet_compiler::entity::{Document, REST};

const SEED_CELLS: [[u16; 2]; 4] = [[0, 0], [0, 1], [1, 0], [1, 1]];
const SHIFTED_CELLS: [[u16; 2]; 4] = [[2, 1], [2, 2], [3, 1], [3, 2]];

struct Dest {
    name: &'static str,
    action: &'static str,
    beat: usize,
    method: &'static str,
    offset: [i32; 2],
    cells: &'static [[u16; 2]],
}

const PULSE_REST: Dest = Dest {
    name: "pulse_rest",
    action: "pulse",
    beat: 0,
    method: "shared_frame",
    offset: [0, 0],
    cells: &SEED_CELLS,
};
const PULSE_SHIFT: Dest = Dest {
    name: "pulse_shift",
    action: "pulse",
    beat: 1,
    method: "unique_patch",
    offset: [2, 1],
    cells: &SHIFTED_CELLS,
};

/// Extend the 2-glyph alpha palette fixture so a 4-cell motif translates by
/// `[2, 1]` on `pulse` beat 1 while beats 0 and 2 (loop seam) share frame 0.
fn translated_motif_fixture() -> Value {
    let mut raw = fixture();
    let layer = &mut raw["representations"]["front"]["layers"][0];
    layer["frames"] = json!([
        ["aaaa....aa", "bbaa......", "..........", ".........."],
        ["aa........", "....aaaa..", "....bbaa..", ".........."],
    ]);
    layer["keys"] = json!({"pulse": [{"frame": 0}, {"frame": 1}, {"frame": 0}]});
    raw
}

fn export_source_bytes(session: &mut Session, rev: &Value) -> Vec<u8> {
    let rev_str = rev.as_str().unwrap();
    let cmd = serde_json::from_value(json!({"op": "export", "revision": rev_str})).unwrap();
    session.execute(cmd).unwrap().files[&format!("sources/{rev_str}.json")].clone()
}

fn assert_slot(table: &Value, rev: &Value, dest: &Dest) {
    assert_eq!(table["revision"], *rev);
    assert_eq!(table["action"], dest.action);
    assert_eq!(table["beat"], dest.beat);
    let groups = table["links"]["groups"].as_array().unwrap();
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0]["id"], "motif");
    let cells: Vec<[u16; 2]> = serde_json::from_value(groups[0]["cells"].clone()).unwrap();
    assert_eq!(cells.len(), dest.cells.len());
    assert_eq!(
        cells.into_iter().collect::<BTreeSet<_>>(),
        dest.cells.iter().copied().collect::<BTreeSet<_>>(),
    );
    assert_eq!(groups[0]["particles"], json!([point("p0_0")]));
}

fn match_and_link(
    session: &mut Session,
    rev: &Value,
    prev_id: &Value,
    dests: &[Dest],
    prior: &[&str],
) -> (Value, Value) {
    let before = bindings(session, rev);
    let before_source = export_source_bytes(session, rev);
    let destinations: Vec<_> = dests
        .iter()
        .map(|d| json!({"name": d.name, "action": d.action, "beat": d.beat}))
        .collect();
    let matching = json!({
        "identity_id": prev_id,
        "target": {"name": "seed", "group": "motif"},
        "destinations": destinations,
    });
    let match_cmd = json!({"op": "identity_match", "revision": rev, "matching": &matching});
    let report = send(session, match_cmd.clone()).unwrap();
    // Preview must be deterministic and leave bindings untouched.
    assert_eq!(send(session, match_cmd).unwrap(), report);
    assert_eq!(bindings(session, rev), before);
    assert_eq!(report["ready"], true);
    assert!(report["match_id"].as_str().is_some_and(|s| !s.is_empty()));
    let expected_matches: Vec<_> = dests
        .iter()
        .map(|d| {
            json!({
                "name": d.name, "action": d.action, "beat": d.beat,
                "group": "motif", "method": d.method, "offset": d.offset,
            })
        })
        .collect();
    assert_eq!(report["matches"], Value::Array(expected_matches));

    let members = report["members"].as_array().unwrap();
    let expected_names: Vec<_> = prior
        .iter()
        .copied()
        .chain(dests.iter().map(|d| d.name))
        .collect();
    assert_eq!(members.len(), expected_names.len());
    for name in expected_names {
        assert!(members.contains(&json!({"name": name, "group": "motif"})));
    }
    assert!(!members.contains(&json!({"name": "seed", "group": "motif"})));

    let link_cmd = json!({
        "op": "identity_link", "base_revision": rev,
        "matching": &matching, "match_id": &report["match_id"],
    });
    let linked = send(session, link_cmd).unwrap();
    assert_eq!(linked["revision"], *rev);
    assert!(linked["identity_id"].is_string() && linked["identity_id"] != *prev_id);
    assert_eq!(linked["bindings"]["previous_id"], *prev_id);
    assert_eq!(linked["bindings"]["pending"], json!({}));
    assert_eq!(bindings(session, rev), linked);
    assert_eq!(export_source_bytes(session, rev), before_source);
    for slot in ["seed", "side"].into_iter().chain(prior.iter().copied()) {
        assert_eq!(
            linked["bindings"]["tables"][slot],
            before["bindings"]["tables"][slot]
        );
    }
    for dest in dests {
        assert_slot(&linked["bindings"]["tables"][dest.name], rev, dest);
    }
    (report, linked)
}

fn run_flow(steps: &[(&[Dest], &[&str])], rgb: [u8; 3]) {
    let (mut session, doc, rev) = open(&translated_motif_fixture());
    save(
        &mut session,
        &rev,
        "seed",
        groups_table(&doc, None, &[("motif", &SEED_CELLS, &["p0_0"])]),
    );
    let mut id = save(
        &mut session,
        &rev,
        "side",
        groups_table(&doc, None, &[("other", &[[4, 0]], &["p1_0"])]),
    );
    let mut members = Value::Null;
    for &(dests, prior) in steps {
        let (report, linked) = match_and_link(&mut session, &rev, &id, dests, prior);
        id = linked["identity_id"].clone();
        members = report["members"].clone();
    }

    let trial = send(
        &mut session,
        json!({
            "op": "identity_trial", "base_revision": &rev, "identity_id": &id,
            "target": {"name": "seed", "group": "motif"},
            "edit": {"kind": "relay", "members": &members, "rgb": rgb},
        }),
    )
    .unwrap();
    assert_eq!(trial["trial"]["eligible"], true);
    assert_eq!(trial["identity_summary"]["changed_cells"], 12);
    assert_eq!(trial["identity_summary"]["changed_particles"], 1);
    assert_eq!(trial["identity_summary"]["relay"]["drawings_changed"], 3);

    let accepted = accept(&mut session, &rev, &trial);
    let (rev2, id_after) = (&accepted["revision"], &accepted["identity_id"]);
    assert!(rev2 != &rev && id_after.is_string() && id_after != &id);

    for (name, group, expected) in [
        ("seed", "motif", rgb),
        ("pulse_shift", "motif", rgb),
        ("pulse_rest", "motif", rgb),
        ("side", "other", [16, 32, 48]),
    ] {
        let cmd = json!({"op": "identity_catalog", "revision": rev2, "target": {"name": name, "group": group}});
        let app = send(&mut session, cmd).unwrap()["appearance"].take();
        assert_eq!(
            (&app["pixel_rgb"], &app["surface_rgb"]),
            (&json!(expected), &json!(expected))
        );
    }

    let doc2: Document = serde_json::from_slice(&export_source_bytes(&mut session, rev2)).unwrap();
    let [r, g, b] = rgb;
    let painted = [
        [r, g, b, 255],
        [r, g, b, 128],
        [r, g, b, 255],
        [r, g, b, 255],
    ];
    for (action, beat, cells) in [
        (REST, 0, &SEED_CELLS),
        ("pulse", 0, &SEED_CELLS),
        ("pulse", 1, &SHIFTED_CELLS),
    ] {
        assert_eq!(
            doc2.source_cells("front", "face", action, beat, cells)
                .unwrap()
                .1,
            painted
        );
    }
    for (action, beat, cell) in [("pulse", 1, [0, 0]), (REST, 0, [4, 0])] {
        assert_eq!(
            doc2.source_cells("front", "face", action, beat, &[cell])
                .unwrap()
                .1,
            [[16, 32, 48, 255]]
        );
    }

    let after = bindings(&mut session, rev2);
    assert_eq!(after["bindings"]["pending"], json!({}));
    for slot in ["seed", "side", "pulse_shift", "pulse_rest"] {
        assert_eq!(after["bindings"]["tables"][slot]["revision"], *rev2);
    }
}

#[test]
fn match_and_link_translated_motif_then_extend_with_shared_frame_and_relay() {
    assert_eq!(capabilities()["identity_action_match"], true);
    run_flow(
        &[(&[PULSE_SHIFT], &[]), (&[PULSE_REST], &["pulse_shift"])],
        [30, 60, 90],
    );
}

#[test]
fn match_and_link_multiple_destinations_atomically_then_relay() {
    run_flow(&[(&[PULSE_REST, PULSE_SHIFT], &[])], [40, 80, 120]);
}
