use serde_json::{json, Value};
use std::{collections::BTreeMap, fs};
use voxlet_compiler::{
    entity::{load_document, Document, Representation},
    media::storage::ScratchDir,
    pipelines::surface::Shape,
};

fn plate() -> Document {
    let samples = (0..2600)
        .map(|i| {
            (
                format!("p{i:04}"),
                json!({
                    "pos":[i%52,i/52,0],"normal":[0,0,1],"radius":0.7
                }),
            )
        })
        .collect::<BTreeMap<_, _>>();
    serde_json::from_value(json!({
      "schema_version":5,"entity_id":"plate","parts":{"face":{"role":"panel"}},
      "representations":{"cloud":{"kind":"surface","spacing":1,"nodes":{
        "face":{"patches":{"top":{"material":{"rgb":[90,60,30]},"shape":{"kind":"points","points":samples}}}}
      }}}
    })).unwrap()
}

#[test]
fn one_point_replaces_one_block_and_both_revisions_reopen() {
    let tmp = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let root = tmp.path();
    let doc = plate();
    let rev = doc.revision().unwrap();
    doc.build(root, None).unwrap();
    let path = root.join(format!("sources/{rev}.json"));
    // Existing single-file revisions remain usable regardless of their size.
    let old = ScratchDir::new(&std::env::temp_dir()).unwrap();
    fs::create_dir(old.path().join("sources")).unwrap();
    fs::write(
        old.path().join(format!("sources/{rev}.json")),
        serde_json::to_vec_pretty(&doc).unwrap(),
    )
    .unwrap();
    assert_eq!(
        Document::read_source(old.path(), &rev)
            .unwrap()
            .revision()
            .unwrap(),
        rev
    );
    let archive = doc.archive(None).unwrap();
    let blocks = || fs::read_dir(root.join("sources/blocks")).unwrap().count();
    let initial = blocks();
    assert!(initial >= 3);
    for (key, bytes) in &archive.files {
        assert_eq!(&fs::read(root.join(key)).unwrap(), bytes);
    }
    assert_eq!(
        load_document(&path).unwrap().unwrap().revision().unwrap(),
        rev
    );
    assert!(fs::metadata(&path).unwrap().len() < 10_000);
    let mut next = doc.clone();
    let Some(Representation::Surface(model)) = next.representations.get_mut("cloud") else {
        panic!()
    };
    let patch = model
        .nodes
        .get_mut("face")
        .unwrap()
        .patches
        .get_mut("top")
        .unwrap();
    let Shape::Points { points } = &mut patch.shape else {
        panic!()
    };
    points.get_mut("p0003").unwrap().pos[2] = 0.1;
    next.build(root, None).unwrap();
    assert_eq!(blocks(), initial + 1);
    for expected in [&doc, &next] {
        let id = expected.revision().unwrap();
        let recovered = Document::read_source(root, &id).unwrap();
        assert_eq!(recovered.revision().unwrap(), id);
        assert_eq!(
            recovered.encode("cloud").unwrap().preview,
            expected.encode("cloud").unwrap().preview
        );
    }
    // A damaged immutable block can neither be accepted nor overwritten.
    let key = archive
        .files
        .keys()
        .find(|k| k.starts_with("sources/blocks/"))
        .unwrap();
    let missing = root.join("detached.json");
    fs::rename(root.join(key), &missing).unwrap();
    let error = Document::read_source(root, &rev).unwrap_err();
    assert!(error.contains(key) && error.contains(&rev), "{error}");
    fs::rename(missing, root.join(key)).unwrap();
    fs::write(root.join(key), b"{}").unwrap();
    assert!(Document::read_source(root, &rev).is_err());
    assert!(doc.build(root, None).is_err());
    assert_eq!(fs::read(root.join(key)).unwrap(), b"{}");
}

#[test]
fn missing_unrelated_or_misdirected_chunks_never_become_editable() {
    let doc = plate();
    let files = doc.archive(None).unwrap().files;
    let rev = doc.revision().unwrap();
    let raw = &files[&format!("sources/{rev}.json")];
    assert!(Document::decode_source(raw, Some("another"), |_| panic!(
        "cannot fetch for wrong revision"
    ))
    .is_err());
    assert!(Document::decode_source(raw, None, |_| Err("missing".into())).is_err());
    let load = |id: &str| Ok(files[&format!("sources/blocks/{id}.json")].clone());
    let mut manifest: Value = serde_json::from_slice(raw).unwrap();
    manifest["source"]["parts"]["face"]["role"] = "other".into();
    assert!(Document::decode_source(&serde_json::to_vec(&manifest).unwrap(), None, load).is_err());
    manifest["groups"][0]["blocks"][0] = "../other".into();
    assert!(
        Document::decode_source(&serde_json::to_vec(&manifest).unwrap(), None, |_| panic!(
            "cannot use path as content ID"
        ))
        .is_err()
    );
}

#[test]
fn timed_sources_round_trip_in_blocks_and_reject_other_versions() {
    let scratch = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let root = scratch.path();
    let legacy = root.join("legacy.json");
    for version in [1, 2, 3, 4, 6, 77] {
        let mut source = plate();
        source.schema_version = version;
        fs::write(&legacy, serde_json::to_vec(&source).unwrap()).unwrap();
        assert!(load_document(&legacy).is_err());
        assert!(source.validate().is_err());
    }
    let old = plate();
    let old_id = old.revision().unwrap();
    old.build(root, None).unwrap();
    let mut next = old.clone();
    next.actions.insert(
        "bob".into(),
        serde_json::from_value(json!({
            "beats_ms":[0,1000],"representation_tracks":{"cloud":{"face":{
                "kind":"trs","keys":[
                    {"ms":0,"translation":[0,0,0],"rotation_quat":[0,0,0,1],"scale":[1,1,1]},
                    {"ms":500,"translation":[0,0,3],"rotation_quat":[0,0,0,1],"scale":[1,1,1]},
                    {"ms":1000,"translation":[0,0,0],"rotation_quat":[0,0,0,1],"scale":[1,1,1]}
                ]
            }}}
        }))
        .unwrap(),
    );
    let count = || fs::read_dir(root.join("sources/blocks")).unwrap().count();
    let before = count();
    assert_eq!(next.build(root, None).unwrap().schema_version, 5);
    assert_eq!(before, count());
    let rev = next.revision().unwrap();
    assert_eq!(
        Document::read_source(root, &rev)
            .unwrap()
            .revision()
            .unwrap(),
        rev
    );
    assert_eq!(
        Document::read_source(root, &old_id).unwrap().schema_version,
        5
    );
    let raw = fs::read(root.join(format!("sources/{rev}.json"))).unwrap();
    let mut manifest: Value = serde_json::from_slice(&raw).unwrap();
    assert_eq!(manifest["source_chunks"], 1);
    manifest["schema_version"] = json!(2);
    assert!(
        Document::decode_source(&serde_json::to_vec(&manifest).unwrap(), None, |_| panic!(
            "reject before reading blocks"
        ))
        .is_err()
    );
}
