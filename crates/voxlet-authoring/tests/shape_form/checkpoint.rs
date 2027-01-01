//! Portable session identity checkpoint persistence, advancement, and reopen tests.
use super::{binding_scope, ink, open, query_identity, solid, source, step};
use serde_json::{json, Value};
use voxlet_authoring::{
    identity::Bindings,
    portable::{capabilities, Session, SessionCommand},
};
use voxlet_compiler::entity::{Document, REST};

fn bindings_at(s: &mut Session, rev: &str) -> Result<Value, String> {
    step(s, json!({"op":"identity_bindings","revision":rev})).map(|o| o.result)
}

fn save(s: &mut Session, base: &str, name: &str, table: Value) -> Result<Value, String> {
    let cmd = json!({"op":"save_identity","base_revision":base,"name":name,"table":table});
    step(s, cmd).map(|o| o.result)
}

fn restore(s: &mut Session, base: &str, id: &str, b: Value) -> Result<Value, String> {
    let cmd = json!({"op":"restore_identity","base_revision":base,"identity_id":id,"bindings":b});
    step(s, cmd).map(|o| o.result)
}

fn stage_mixed(s: &mut Session, base: &str) -> String {
    let cmd = json!({"op":"shape_trial","base_revision":base,"tasks":[ink(),solid()]});
    step(s, cmd).unwrap().result["candidate_revision"]
        .as_str()
        .unwrap()
        .to_owned()
}

fn accept(s: &mut Session, base: &str, cand: &str) -> Value {
    let cmd = json!({"op":"accept","base_revision":base,"candidate_revision":cand});
    step(s, cmd).unwrap().result
}

fn bindings_id(b: &Value) -> String {
    serde_json::from_value::<Bindings>(b.clone())
        .unwrap()
        .id()
        .unwrap()
}

fn edit(base: &Value, f: impl FnOnce(&mut Value)) -> Value {
    let mut v = base.clone();
    f(&mut v);
    v
}

#[test]
fn portable_checkpoint_persists_advances_and_reopens_exact_bindings() {
    assert_eq!(capabilities()["identity_persistence"], json!(true));
    let doc = source();
    let (mut s, base) = open(&doc);
    let table = binding_scope(&doc)["table"].clone();
    let empty = |r| json!({"entity_id":"sample","revision":r,"identity_id":null,"bindings":null});
    assert_eq!(bindings_at(&mut s, &base).unwrap(), empty(&base));
    assert!(bindings_at(&mut s, "stale").is_err());
    assert!(save(&mut s, "stale", "panel", table.clone()).is_err());
    let extra = json!({"op":"save_identity","base_revision":base,"name":"panel","table":table,"extra":true});
    assert!(serde_json::from_value::<SessionCommand>(extra).is_err());
    assert_eq!(bindings_at(&mut s, &base).unwrap(), empty(&base));

    // Save initial "panel" binding and verify active readback.
    let saved = save(&mut s, &base, "panel", table.clone()).unwrap();
    let saved_id = saved["identity_id"].as_str().unwrap().to_owned();
    let sb = &saved["bindings"];
    assert_eq!(saved_id, bindings_id(sb));
    assert_eq!(
        (&sb["tables"]["panel"], &sb["pending"]),
        (&table, &json!({}))
    );
    assert!(sb.get("previous_id").is_none() && sb.get("transition_id").is_none());
    assert_eq!(bindings_at(&mut s, &base).unwrap(), saved);

    // Active draft keeps old bindings readable, blocks save/restore, and discards cleanly.
    let candidate = stage_mixed(&mut s, &base);
    assert!(
        bindings_at(&mut s, &base).unwrap() == saved && bindings_at(&mut s, &candidate).is_err()
    );
    assert!(save(&mut s, &base, "panel", table.clone()).is_err());
    assert!(save(&mut s, &base, "other", table.clone()).is_err());
    assert!(restore(&mut s, &base, &saved_id, sb.clone()).is_err());
    step(
        &mut s,
        json!({"op":"discard","candidate_revision":candidate}),
    )
    .unwrap();
    assert_eq!(bindings_at(&mut s, &base).unwrap(), saved);
    let accepted = stage_mixed(&mut s, &base);
    assert_eq!(accepted, candidate);
    let acc_out = accept(&mut s, &base, &accepted);

    // Verify advanced checkpoint, stable identity_id across accept/export, and fresh reopen.
    assert!(bindings_at(&mut s, &base).is_err());
    let checkpoint = bindings_at(&mut s, &accepted).unwrap();
    let checkpoint_id = checkpoint["identity_id"].as_str().unwrap().to_owned();
    let ck = &checkpoint["bindings"];
    let cells = json!([[0, 0], [1, 0], [2, 0], [3, 0]]);
    assert_eq!(acc_out["identity_id"], checkpoint_id);
    assert_eq!(checkpoint_id, bindings_id(ck));
    assert!(checkpoint_id != saved_id && ck["previous_id"] == saved_id);
    assert!(ck["transition_id"].is_string() && ck["pending"] == json!({}));
    let group = &ck["tables"]["panel"]["links"]["groups"][0];
    assert_eq!(
        (&ck["tables"]["panel"]["revision"], &group["cells"]),
        (&json!(accepted), &cells)
    );
    assert_eq!(
        group["particles"],
        json!([{"kind":"point","patch":"strip","point_id":"rim"}])
    );
    assert!(restore(&mut s, &accepted, &checkpoint_id, ck.clone()).is_err());
    let exp_out = step(&mut s, json!({"op":"export","revision":accepted})).unwrap();
    assert_eq!(exp_out.result["identity_id"], checkpoint_id);
    let src = &exp_out.files[&format!("sources/{accepted}.json")];
    let exported: Document = serde_json::from_slice(src).unwrap();
    let (mut fresh, reopened) = open(&exported);
    assert!(
        reopened == accepted && bindings_at(&mut fresh, &accepted).unwrap() == empty(&accepted)
    );

    // Reject wrong id/revision, stale snapshot, and tampered tables (raw or recomputed digest).
    assert!(restore(&mut fresh, &accepted, "0000000000000000", ck.clone()).is_err());
    assert!(restore(&mut fresh, &base, &checkpoint_id, ck.clone()).is_err());
    assert!(restore(&mut fresh, &accepted, &saved_id, sb.clone()).is_err());
    let bad = edit(ck, |b| {
        b["tables"]["panel"]["links"]["groups"][0]["cells"] = json!([[0, 0]])
    });
    assert!(restore(&mut fresh, &accepted, &checkpoint_id, bad).is_err());
    for bad in [
        edit(ck, |b| b["entity_id"] = json!("other")),
        edit(ck, |b| b["revision"] = json!(base)),
        edit(ck, |b| b["tables"]["panel"]["revision"] = json!(base)),
        edit(ck, |b| {
            b["tables"]["panel"]["links"]["groups"][0]["cells"] = json!([[99, 0]])
        }),
        edit(ck, |b| {
            b["tables"]["panel"]["links"] = json!({"kind":"grid","patch":"strip"})
        }),
    ] {
        assert!(restore(&mut fresh, &accepted, &bindings_id(&bad), bad).is_err());
    }
    assert_eq!(
        bindings_at(&mut fresh, &accepted).unwrap(),
        empty(&accepted)
    );

    // Single-use restore succeeds once, rejects repeats, and supports one readback on the table.
    let restored = restore(&mut fresh, &accepted, &checkpoint_id, ck.clone()).unwrap();
    assert!(restored == checkpoint && bindings_at(&mut fresh, &accepted).unwrap() == checkpoint);
    assert!(restore(&mut fresh, &accepted, &checkpoint_id, ck.clone()).is_err());
    let returned_table = &restored["bindings"]["tables"]["panel"];
    let cell = json!({"kind":"pixel","cell":[3,0]});
    let back = query_identity(&mut fresh, &accepted, returned_table, cell, None).unwrap();
    let px = [8, 9, 10, 127];
    assert_eq!(
        (&back["group"]["id"], &back["group"]["cells"]),
        (&json!("edge"), &cells)
    );
    assert_eq!(
        (&back["source_frame"], &back["rgba"]),
        (&json!(1), &json!([px, px, px, px]))
    );
    assert_eq!(back["materials"][0]["rgb"], json!([33, 44, 55]));

    // Reject restore over a saved-only session or an accepted session without prior bindings.
    let (mut saved_only, _) = open(&exported);
    save(&mut saved_only, &accepted, "panel", returned_table.clone()).unwrap();
    assert!(restore(&mut saved_only, &accepted, &checkpoint_id, ck.clone()).is_err());
    let (mut acc_only, orig) = open(&doc);
    let cand = stage_mixed(&mut acc_only, &orig);
    accept(&mut acc_only, &orig, &cand);
    assert!(restore(&mut acc_only, &accepted, &checkpoint_id, ck.clone()).is_err());
}

#[test]
fn portable_identity_catalog_and_named_paint_trial() {
    assert_eq!(capabilities()["identity_partition"], json!(true));
    assert_eq!(
        capabilities()["identity_trial"],
        json!(["paint", "deform", "flow", "adapt", "coordinate", "relay"])
    );
    let doc = source();
    let (mut s, base) = open(&doc);
    let table = binding_scope(&doc)["table"].clone();
    let target = json!({"name":"panel","group":"edge"});
    let alias = json!({"name":"alias","group":"edge"});
    let rgb = [190_u8, 80, 40];
    let catalog = |s: &mut Session, rev: &str, tgt: Option<&Value>| {
        let mut cmd = json!({"op":"identity_catalog","revision":rev});
        if let Some(tgt) = tgt {
            cmd["target"] = tgt.clone();
        }
        step(s, cmd).map(|o| o.result)
    };
    let paint = |s: &mut Session, rev: &str, id: &str, tgt: &Value, rgb: [u8; 3]| {
        step(
            s,
            json!({"op":"identity_trial","base_revision":rev,"identity_id":id,
            "target":tgt,"edit":{"kind":"paint","rgb":rgb}}),
        )
        .map(|o| o.result)
    };

    // Unbound catalog is empty; targeted reads, trials, and strict JSON violations fail.
    assert_eq!(
        catalog(&mut s, &base, None).unwrap(),
        json!({"entity_id":"sample","revision":base,"identity_id":null,"targets":[],"pending":{}})
    );
    assert!(catalog(&mut s, &base, Some(&target)).is_err());
    assert!(paint(&mut s, &base, "0000000000000000", &target, rgb).is_err());
    for bad in [
        json!({"op":"identity_catalog","revision":base,"target":null}),
        json!({"op":"identity_catalog","revision":base,"target":{"name":"panel","group":"edge","extra":true}}),
        json!({"op":"identity_trial","base_revision":base,"identity_id":"0000000000000000",
            "target":target,"edit":{"kind":"paint","rgb":[256,0,0]}}),
    ] {
        assert!(serde_json::from_value::<SessionCommand>(bad).is_err());
    }

    // Two saves on the same revision invalidate the earlier identity_id; catalog filters cleanly.
    let stale_id = save(&mut s, &base, "panel", table.clone()).unwrap()["identity_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let saved_id = save(&mut s, &base, "alias", table.clone()).unwrap()["identity_id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_ne!(saved_id, stale_id);
    let entry = |t: &Value| {
        json!({"target":t,"part":"panel","pixels":"ink","surface":"solid",
        "action":REST,"beat":0,"cell_count":1,"particle_count":1})
    };
    assert_eq!(
        catalog(&mut s, &base, None).unwrap(),
        json!({"entity_id":"sample","revision":base,"identity_id":saved_id,
            "targets":[entry(&alias),entry(&target)],"pending":{}})
    );
    let before = catalog(&mut s, &base, Some(&target)).unwrap();
    assert_eq!(
        (&before["targets"], &before["appearance"]),
        (
            &json!([entry(&target)]),
            &json!({"source_frame":0,"pixel_rgb":[8,9,10],"surface_rgb":[33,44,55]})
        )
    );
    assert!(catalog(
        &mut s,
        &base,
        Some(&json!({"name":"panel","group":"other"}))
    )
    .is_err());
    assert!(paint(&mut s, &base, &stale_id, &target, rgb).is_err());

    // Stage compact named paint matching the legacy proposal, then reject a second trial.
    let manual = query_identity(
        &mut s,
        &base,
        &table,
        json!({"kind":"pixel","cell":[0,0]}),
        Some(rgb),
    )
    .unwrap();
    let staged = paint(&mut s, &base, &saved_id, &target, rgb).unwrap();
    let cand = staged["candidate_revision"].as_str().unwrap().to_owned();
    assert_eq!(
        staged["candidate_revision"],
        manual["proposal"]["candidate_revision"]
    );
    assert_eq!(staged["trial"]["eligible"], true);
    assert!(staged["trial"].get("mutations").is_none() && staged.get("next_table").is_none());
    assert_eq!(
        staged["identity_summary"],
        json!({"target":target,"edit":{"kind":"paint","rgb":rgb},"identity_id":saved_id,
            "part":"panel","pixels":"ink","surface":"solid","action":REST,"beat":0,
            "cell_count":1,"particle_count":1,"source_frame":0,"changed_cells":1,
            "changed_particles":1,"surface_scope":"shared","also_affected":[alias]})
    );
    assert!(paint(&mut s, &base, &saved_id, &target, [12, 34, 56]).is_err());
    assert!(catalog(&mut s, &cand, None).is_err());

    // Discard preserves accepted state; re-stage + accept advances identity_id and appearance.
    step(&mut s, json!({"op":"discard","candidate_revision":cand})).unwrap();
    assert_eq!(catalog(&mut s, &base, Some(&target)).unwrap(), before);
    assert_eq!(
        paint(&mut s, &base, &saved_id, &target, rgb).unwrap()["candidate_revision"],
        cand
    );
    let next_id = accept(&mut s, &base, &cand)["identity_id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_ne!(next_id, saved_id);
    let after = catalog(&mut s, &cand, Some(&target)).unwrap();
    assert_eq!(
        (&after["revision"], &after["identity_id"]),
        (&json!(cand), &json!(next_id))
    );
    assert_eq!(
        (
            &after["appearance"]["pixel_rgb"],
            &after["appearance"]["surface_rgb"]
        ),
        (&json!(rgb), &json!(rgb))
    );
    assert!(catalog(&mut s, &base, None).is_err());
    assert!(paint(&mut s, &base, &saved_id, &target, [12, 34, 56]).is_err());
    assert!(paint(&mut s, &cand, &saved_id, &target, [12, 34, 56]).is_err());
}

#[test]
fn portable_identity_trial_preserves_visual_review_gate() {
    let doc = source();
    let (mut s, base) = open(&doc);
    let saved = save(&mut s, &base, "panel", binding_scope(&doc)["table"].clone()).unwrap();
    let id = saved["identity_id"].as_str().unwrap();

    // Stage a named paint trial that adds a visual review gate.
    let staged = step(
        &mut s,
        json!({"op":"identity_trial","base_revision":base,"identity_id":id,
            "target":{"name":"panel","group":"edge"},
            "edit":{"kind":"paint","rgb":[190,80,40]},
            "add_goals":{"visual_review":true}}),
    )
    .unwrap()
    .result;
    let cand = staged["candidate_revision"].as_str().unwrap();
    assert_eq!(staged["requires_visual_review"], json!(true));
    assert!(step(
        &mut s,
        json!({"op":"accept","base_revision":base,"candidate_revision":cand})
    )
    .is_err());
    assert_eq!(bindings_at(&mut s, &base).unwrap(), saved);
    step(&mut s, json!({"op":"discard","candidate_revision":cand})).unwrap();
}
