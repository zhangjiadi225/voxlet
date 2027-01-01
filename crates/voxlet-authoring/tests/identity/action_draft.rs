use crate::fixture;
use crate::named::{bindings, groups_table, open, paint_trial, save, send};
use serde_json::{json, Value};

#[test]
fn pending_draft_blocks_link_until_discard_and_restore_preserves_linked_slots() {
    let (mut session, doc, rev) = open(&fixture());
    let id = save(
        &mut session,
        &rev,
        "seed",
        groups_table(&doc, None, &[("g", &[[0, 0]], &["p0_0"])]),
    );
    let matching = json!({
        "identity_id": &id,
        "target": {"name": "seed", "group": "g"},
        "destinations": [{"name": "p0", "action": "pulse", "beat": 0}],
    });
    let match_cmd = json!({"op": "identity_match", "revision": &rev, "matching": &matching});
    let preview = send(&mut session, match_cmd.clone()).unwrap();
    assert_eq!(preview["ready"], true);
    let link_cmd = json!({
        "op": "identity_link", "base_revision": &rev,
        "matching": &matching, "match_id": &preview["match_id"],
    });
    let before = bindings(&mut session, &rev);

    // Pending paint draft on seed leaves inspect on accepted state and blocks link.
    let draft = send(
        &mut session,
        paint_trial(&rev, &id, "seed", "g", [30, 60, 90]),
    )
    .unwrap();
    let cand = &draft["candidate_revision"];
    assert_eq!(send(&mut session, match_cmd).unwrap(), preview);
    assert!(send(
        &mut session,
        json!({"op": "identity_match", "revision": cand, "matching": &matching})
    )
    .is_err());
    assert!(send(&mut session, link_cmd.clone()).is_err());
    assert_eq!(bindings(&mut session, &rev), before);
    assert!(send(&mut session, json!({"op": "export", "revision": cand})).is_ok());

    // Discarding the draft lets the same preview link cleanly.
    send(
        &mut session,
        json!({"op": "discard", "candidate_revision": cand}),
    )
    .unwrap();
    let linked = send(&mut session, link_cmd).unwrap();
    assert_eq!(linked["revision"], rev);
    assert_eq!(linked["bindings"]["tables"]["p0"]["action"], "pulse");
    assert_eq!(bindings(&mut session, &rev), linked);

    // Restoring exported doc + linked bindings preserves linked participants.
    let exported = session
        .execute(serde_json::from_value(json!({"op": "export", "revision": &rev})).unwrap())
        .unwrap();
    let key = format!("sources/{}.json", rev.as_str().unwrap());
    let raw: Value = serde_json::from_slice(&exported.files[&key]).unwrap();
    let (mut restored, _, rev2) = open(&raw);
    let out = send(
        &mut restored,
        json!({
            "op": "restore_identity", "base_revision": &rev2,
            "identity_id": &linked["identity_id"], "bindings": &linked["bindings"],
        }),
    )
    .unwrap();
    assert_eq!(out, linked);
    let cat = send(
        &mut restored,
        json!({
            "op": "identity_catalog", "revision": &rev2, "target": {"name": "p0", "group": "g"}
        }),
    )
    .unwrap();
    assert_eq!(cat["appearance"]["pixel_rgb"], json!([16, 32, 48]));
}
