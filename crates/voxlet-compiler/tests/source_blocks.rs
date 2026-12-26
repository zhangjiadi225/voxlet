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
      "schema_version":2,"entity_id":"plate","parts":{"face":{"role":"panel"}},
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
