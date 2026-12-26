#![cfg(not(target_arch = "wasm32"))]
use serde_json::json;
use std::fs;
use voxlet_authoring::{
    guard::Policy,
    repository::{Command, Index, State},
};
use voxlet_compiler::{entity::Document, media::storage::ScratchDir};

fn source() -> Document {
    serde_json::from_value(json!({
        "schema_version":2,"entity_id":"sail","tags":["marine"],"license":"MIT",
        "parts":{"flag":{"role":"cloth"}},
        "actions":{"wind":{"beats_ms":[0,100,200],"angles_deg":{"flag":[0,5,0]}}},
        "representations":{"small":{"kind":"pixels","canvas":[12,12],"palette":{"x":"#ffeecc"},
            "layers":[{"part":"flag","offset":[2,3],"frames":[["xx","xx"]]}]}}
    }))
    .unwrap()
}
fn cmd(base: &str, id: &str, mut v: serde_json::Value) -> Command {
    v["operation_id"] = json!(id);
    v["base_revision"] = json!(base);
    serde_json::from_value(v).unwrap()
}
fn propose(base: &str, id: &str, x: i32) -> Command {
    cmd(
        base,
        id,
        json!({"mode":"trial","changes":[{"rep":"small","ops":[
        {"part":"flag","op":"shift_layer","action":"wind","beat":1,"delta_px":[x,0]}]}]}),
    )
}

#[test]
fn timed_edits_preserve_legacy_identity_discard_replay_history_and_pinned_casts() {
    let tmp = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let project = tmp.path().join("flag");
    let root = project.as_path();
    let doc = source();
    let base = doc.revision().unwrap();
    // This is the canonical v2 source hash, including its original field order.
    assert_eq!(base, "728f17d6024abfbe");
    Index::create(root, &doc, Policy::default()).unwrap();
    let read = || {
        Index::open(root)
            .unwrap()
            .current(root)
            .unwrap()
            .source(root)
            .unwrap()
    };
    let cast =
        |revision: &str| {
            serde_json::from_value::<voxlet_authoring::scene::Cast>(json!({
            "id":"flags","assets":{"flag":{"rep":"small","directory":"flag","revision":revision}},
            "actors":{"sail":{"asset":"flag"}}
        })).unwrap().resolve(tmp.path())
        };
    let insert = |id| {
        cmd(
            &base,
            id,
            json!({"mode":"trial","changes":[{"rep":"small","ops":[
                {"op":"insert_key","part":"flag","action":"wind","key":{"ms":50,"deg":3}}
            ]}]}),
        )
    };
    let draft = Index::apply(root, &insert("discarded")).unwrap();
    let next = draft.candidate_revision;
    assert!(cast(&next).is_err());
    Index::apply(root, &cmd(&base, "discarded", json!({"mode":"discard"}))).unwrap();
    assert_eq!(read().revision().unwrap(), base);
    for op in ["apply", "other"] {
        let draft = Index::apply(root, &insert(op)).unwrap();
        assert!(draft.eligible);
        assert_eq!(draft.candidate_revision, next);
    }
    let accept = |op| {
        cmd(
            &base,
            op,
            json!({"mode":"accept","candidate_revision":next}),
        )
    };
    let changed = Index::open(root).unwrap().draft(root, "apply").unwrap();
    assert_eq!(changed.build.schema_version, 3);
    let path = root.join(&changed.build.representations["small"].vxc_path);
    let saved = fs::read(&path).unwrap();
    fs::write(&path, b"broken").unwrap();
    assert!(Index::apply(root, &accept("apply")).is_err());
    fs::write(&path, saved).unwrap();
    assert_eq!(read().schema_version, 2);
    for _ in 0..2 {
        Index::apply(root, &accept("apply")).unwrap();
        assert_eq!(read().revision().unwrap(), next);
        assert_eq!(Index::open(root).unwrap().repository.history.len(), 2);
    }
    assert!(Index::apply(root, &accept("other")).is_err());
    assert_eq!(cast(&base).unwrap().stage.sources["flag"].revision, base);
    Index::apply(
        root,
        &cmd(&next, "undo", json!({"mode":"restore","revision":base})),
    )
    .unwrap();
    assert_eq!(read().revision().unwrap(), base);
    assert_eq!(read().schema_version, 2);
    assert_eq!(Index::open(root).unwrap().repository.history.len(), 3);
    assert!(Index::apply(root, &accept("other")).is_err());
    assert_eq!(cast(&next).unwrap().stage.sources["flag"].revision, next);
}

#[test]
fn a_blocked_v2_source_can_be_restored_only_with_its_original_point_blocks() {
    let tmp = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let root = tmp.path();
    let mut value = serde_json::to_value(source()).unwrap();
    let points: std::collections::BTreeMap<_, _> = (0..1025)
        .map(|i| {
            (
                format!("p{i}"),
                json!({"pos":[i%32,i/32,0],"normal":[0,0,1],"radius":0.75}),
            )
        })
        .collect();
    value["representations"]["solid"] = json!({"kind":"surface","spacing":1,"nodes":{
        "flag":{"axis":[0,1,0],"patches":{
            "face":{"shape":{"kind":"points","points":points},"material":{"rgb":[220,180,90]}}
        }}
    }});
    let old: Document = serde_json::from_value(value).unwrap();
    let base = old.revision().unwrap();
    Index::create(root, &old, Policy::default()).unwrap();
    let manifest = |revision: &str| {
        serde_json::from_slice::<serde_json::Value>(
            &fs::read(root.join(format!("sources/{revision}.json"))).unwrap(),
        )
        .unwrap()
    };
    let original = manifest(&base);
    assert_eq!(original["source_chunks"], 1);
    assert_eq!(original["schema_version"], 2);
    assert_eq!(original["revision"], base);
    let draft = Index::apply(
        root,
        &cmd(
            &base,
            "key",
            json!({
                "mode":"trial","changes":[{"rep":"solid","ops":[
                    {"op":"insert_key","part":"flag","action":"wind","key":{"ms":50,"deg":3}}
                ]}]
            }),
        ),
    )
    .unwrap();
    let next = draft.candidate_revision;
    let updated = manifest(&next);
    assert_eq!(updated["schema_version"], 3);
    assert_eq!(updated["source"]["schema_version"], 3);
    assert_eq!(updated["groups"], original["groups"]);
    let accept = cmd(
        &base,
        "key",
        json!({"mode":"accept","candidate_revision":next}),
    );
    let block = original["groups"][0]["blocks"][0].as_str().unwrap();
    let path = root.join(format!("sources/blocks/{block}.json"));
    let bytes = fs::read(&path).unwrap();
    fs::write(&path, b"{}").unwrap();
    assert!(Index::apply(root, &accept).is_err());
    assert_eq!(Index::open(root).unwrap().repository.history.len(), 1);
    fs::write(&path, bytes).unwrap();
    Index::apply(root, &accept).unwrap();
    let restore = cmd(&next, "restore", json!({"mode":"restore","revision":base}));
    Index::apply(root, &restore).unwrap();
    let restored = Index::open(root)
        .unwrap()
        .current(root)
        .unwrap()
        .source(root)
        .unwrap();
    assert_eq!(restored.schema_version, 2);
    assert_eq!(restored.revision().unwrap(), base);
}

#[test]
fn restart_stale_writers_operation_replay_and_restore() {
    let tmp = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let root = tmp.path();
    let doc = source();
    let base = doc.revision().unwrap();
    Index::create(root, &doc, Policy::default()).unwrap();
    let first = Index::apply(root, &propose(&base, "a", 1)).unwrap();
    let stale = Index::apply(root, &propose(&base, "b", 2)).unwrap();
    assert!(Index::apply(root, &propose(&base, "a", 2)).is_err());
    assert!(doc.build(root, None).is_err());
    let read = || {
        Index::open(root)
            .unwrap()
            .current(root)
            .unwrap()
            .source(root)
            .unwrap()
            .revision()
            .unwrap()
    };
    assert_eq!(read(), base);
    let accept =
        |op: &str, r: &str| cmd(&base, op, json!({"mode":"accept","candidate_revision":r}));
    let request = accept("a", &first.candidate_revision);
    for attempt in 0..2 {
        let (entry, work) = Index::apply_with_work(root, &request).unwrap();
        if attempt == 0 {
            assert_eq!(work.unwrap().rebuilt_representations, ["small"]);
        } else {
            assert!(work.is_none());
        }
        assert_eq!(entry.state, State::Accepted);
        assert_eq!(read(), first.candidate_revision);
    }
    assert_eq!(Index::open(root).unwrap().repository.history.len(), 2);
    assert!(Index::apply(root, &accept("b", &stale.candidate_revision)).is_err());
    let restore = cmd(
        &first.candidate_revision,
        "undo",
        json!({"mode":"restore","revision":base}),
    );
    assert_eq!(Index::apply(root, &restore).unwrap().state, State::Restored);
    assert_eq!(read(), base);
    // Same source after undo must not resurrect a pre-undo draft.
    assert!(Index::apply(root, &accept("b", &stale.candidate_revision)).is_err());
    let discard = cmd(&base, "b", json!({"mode":"discard"}));
    assert_eq!(
        Index::apply(root, &discard).unwrap().state,
        State::Discarded
    );
    assert!(Index::apply(root, &accept("b", &stale.candidate_revision)).is_err());
}

#[test]
fn writer_lock_partial_save_and_altered_dependencies_do_not_publish() {
    let tmp = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let root = tmp.path();
    let doc = source();
    let base = doc.revision().unwrap();
    Index::create(root, &doc, Policy::default()).unwrap();
    let snapshot = || fs::read(root.join("entity-build.json")).unwrap();
    let before = snapshot();
    let request = propose(&base, "save", 1);
    let lock = fs::File::open(root.join(".authoring.lock")).unwrap();
    lock.try_lock().unwrap();
    assert!(Index::apply(root, &request).is_err());
    drop(lock);
    let sources = root.join("sources");
    let field = doc
        .edited(
            "small",
            &[serde_json::from_value(json!({
                "part":"flag","op":"shift_layer","action":"wind","beat":1,"delta_px":[1,0]
            }))
            .unwrap()],
        )
        .unwrap()
        .revision()
        .unwrap();
    let obstruct = sources.join(format!("{field}.json"));
    fs::create_dir(&obstruct).unwrap();
    assert!(Index::apply(root, &request).is_err());
    assert_eq!(snapshot(), before);
    fs::remove_dir(&obstruct).unwrap();
    let staged = Index::apply(root, &request).unwrap();
    let prior = snapshot();
    let index = Index::open(root).unwrap();
    let candidate = index.draft(root, "save").unwrap();
    let accept = cmd(
        &base,
        "save",
        json!({"mode":"accept","candidate_revision":staged.candidate_revision}),
    );
    let source_file = sources.join(format!("{}.json", staged.candidate_revision));
    let original = fs::read(&source_file).unwrap();
    fs::write(&source_file, serde_json::to_vec(&doc).unwrap()).unwrap();
    assert!(Index::apply(root, &accept)
        .unwrap_err()
        .contains("revision"));
    assert_eq!(snapshot(), prior);
    fs::write(&source_file, original).unwrap();
    fs::write(
        root.join(&candidate.build.representations["small"].vxc_path),
        b"broken",
    )
    .unwrap();
    assert!(Index::apply(root, &accept).is_err());
    assert_eq!(snapshot(), prior);
    Index::open(root)
        .unwrap()
        .current(root)
        .unwrap()
        .verify(root)
        .unwrap();
}

#[test]
fn reopening_for_edit_checks_clip_inventory_even_when_recompiling() {
    for old_compiler in [false, true] {
        let tmp = ScratchDir::new(&std::env::temp_dir()).unwrap();
        let root = tmp.path();
        let doc = source();
        let mut index = Index::create(root, &doc, Policy::default()).unwrap();
        let mut active = index.current(root).unwrap();
        // Keep the index and its content-addressed record in sync. Only the
        // archive can establish that this clip is missing.
        let rep = active.build.representations.get_mut("small").unwrap();
        if old_compiler {
            rep.asset.as_mut().unwrap().compiler_version = 0;
        }
        rep.clip_ids.push("absent".into());
        let record = serde_json::to_vec_pretty(&active).unwrap();
        let id = format!("{:016x}", voxlet_format::fnv1a_64(&record));
        fs::write(root.join(format!("records/{id}.json")), record).unwrap();
        index.repository.history.push(id);
        index.build = active.build;
        let file = root.join("entity-build.json");
        let bytes = serde_json::to_vec_pretty(&index).unwrap();
        fs::write(&file, &bytes).unwrap();
        let command = propose(&doc.revision().unwrap(), "edit", 1);
        let error = Index::apply(root, &command).unwrap_err();
        assert!(error.contains("clip inventory"), "{error}");
        assert_eq!(fs::read(file).unwrap(), bytes);
    }
}

#[test]
fn missing_visual_evidence_does_not_change_the_active_version() {
    let tmp = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let root = tmp.path();
    let doc = source();
    let base = doc.revision().unwrap();
    Index::create(
        root,
        &doc,
        Policy {
            visual_review: true,
            ..Default::default()
        },
    )
    .unwrap();
    let staged = Index::apply(root, &propose(&base, "paint", 1)).unwrap();
    let accept = cmd(
        &base,
        "paint",
        json!({"mode":"accept","candidate_revision":staged.candidate_revision}),
    );
    assert!(Index::apply(root, &accept).unwrap_err().contains("review"));
    assert_eq!(
        Index::open(root)
            .unwrap()
            .current(root)
            .unwrap()
            .report
            .revision,
        base
    );
}

#[test]
fn moved_library_uses_relative_paths_and_distinguishes_playback_from_editable_source() {
    use voxlet_authoring::repository::catalog::Search;
    let tmp = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let root = tmp.path().join("initial");
    let doc = source();
    Index::create(&root, &doc, Policy::default()).unwrap();
    let moved = tmp.path().join("moved");
    fs::rename(root, &moved).unwrap();
    let q: Search = serde_json::from_value(
        json!({"tags":["marine"],"license":"MIT","part":{"role":"cloth"},"actions":["wind"]}),
    )
    .unwrap();
    let result = q.scan(tmp.path()).unwrap();
    assert_eq!(result.matches.len(), 1);
    assert!(result.matches[0].editable);
    assert_eq!(result.matches[0].directory, std::path::Path::new("moved"));
    fs::remove_file(moved.join(format!("sources/{}.json", doc.revision().unwrap()))).unwrap();
    let result = q.scan(tmp.path()).unwrap();
    assert!(!result.matches[0].editable);
    assert!(!result.matches[0].reviewed);
    assert!(result.matches[0].playable["small"]
        .iter()
        .any(|s| s == "wind"));
    let index = Index::open(&moved).unwrap();
    fs::write(
        moved.join(&index.build.representations["small"].vxc_path),
        b"tampered",
    )
    .unwrap();
    assert!(q.scan(tmp.path()).unwrap().matches.is_empty());
}

#[test]
fn restoring_an_unfinished_source_keeps_its_unmet_checks() {
    let tmp = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let root = tmp.path();
    let mut doc = source();
    doc.actions.clear();
    let base = doc.revision().unwrap();
    let policy = serde_json::from_value(json!({"rules":{"visible":{
       "kind":"visible","rep":"small","action":"wind","part":"flag","min_pixels":1
    }}}))
    .unwrap();
    let initial = Index::create(root, &doc, policy).unwrap();
    assert!(!initial.current(root).unwrap().report.passed());
    let trial = cmd(
        &base,
        "animate",
        json!({"mode":"trial","changes":[{"rep":"small","ops":[{
           "op":"animate","action":"wind","part":"flag","beats_ms":[0,100,200],"angles_deg":[0,5,0]
        }]}]}),
    );
    let draft = Index::apply(root, &trial).unwrap();
    assert!(draft.eligible);
    let fixed = draft.candidate_revision;
    Index::apply(
        root,
        &cmd(
            &base,
            "animate",
            json!({"mode":"accept","candidate_revision":fixed}),
        ),
    )
    .unwrap();
    let prior = Index::apply(
        root,
        &cmd(&fixed, "undo", json!({"mode":"restore","revision":base})),
    )
    .unwrap();
    assert_eq!(prior.state, State::Restored);
    assert!(!prior.eligible);
    let redo = Index::apply(
        root,
        &cmd(&base, "redo", json!({"mode":"restore","revision":fixed})),
    )
    .unwrap();
    assert!(redo.eligible);
}

#[test]
fn ordinary_builds_cannot_reset_a_project_or_race_its_writer() {
    use voxlet_compiler::entity::compile_entity_manifest;
    let tmp = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let root = &tmp.path().join("project");
    let legacy = tmp.path().join("legacy.json");
    fs::write(&legacy, r#"{"entity_id":"legacy","representations":{"flag":{"kind":"pixel_grid","src":"grid.json"}}}"#).unwrap();
    fs::write(
        tmp.path().join("grid.json"),
        r##"{"id":"flag","palette":{"x":"#ffaa00"},"frames":[["xx","xx"]]}"##,
    )
    .unwrap();
    let doc = source();
    fs::create_dir(root).unwrap();
    let lock = fs::File::create(root.join(".authoring.lock")).unwrap();
    lock.lock().unwrap();
    assert!(compile_entity_manifest(&legacy, root, None).is_err());
    assert!(doc.build(root, Some("small")).is_err());
    assert!(!root.join("reps").exists());
    drop(lock);
    Index::create(root, &doc, Policy::default()).unwrap();
    let draft = Index::apply(root, &propose(&doc.revision().unwrap(), "edit", 1)).unwrap();
    let original = fs::read(root.join("entity-build.json")).unwrap();
    assert!(compile_entity_manifest(&legacy, root, None).is_err());
    assert!(doc.build(root, None).is_err());
    assert!(!root.join("work").exists());
    assert_eq!(original, fs::read(root.join("entity-build.json")).unwrap());
    let index = Index::open(root).unwrap();
    index.current(root).unwrap().verify(root).unwrap();
    assert_eq!(
        index.draft(root, "edit").unwrap().report.revision,
        draft.candidate_revision
    );
    for _ in 0..2 {
        compile_entity_manifest(&legacy, &tmp.path().join("ordinary"), None).unwrap();
    }
}
