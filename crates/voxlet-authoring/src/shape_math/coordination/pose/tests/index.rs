use super::{assembly, axes, Addresses, Group, SourceMap, Worlds};
use serde_json::json;
use std::collections::BTreeMap;

fn group(name: &str, id: &str, yaw: i32) -> Group {
    serde_json::from_value(json!({
        "rep":"solid","action":"cycle",
        "camera":{"size":[64,64],"target":[0,0,0],"yaw_deg":yaw,"pitch_deg":0,"ortho_height":32},
        "markers":{(name):{"part":"arm","particle":{"kind":"point","patch":"strip","point_id":id}}}
    }))
    .unwrap()
}

#[test]
fn views_pay_for_one_surface_scan_and_keep_separate_morph_branches() {
    let doc = assembly();
    let products = BTreeMap::from([(String::from("solid"), doc.compile("solid").unwrap())]);
    let product = &products["solid"];
    let SourceMap::Surface { parts } = &product.locations else {
        panic!("missing surface")
    };
    let groups = BTreeMap::from([
        (String::from("front"), group("front", "center", 0)),
        (String::from("tilt"), group("tilt", "center", 35)),
        (String::from("edge"), group("edge", "edge", 15)),
        (String::from("missing"), group("missing", "gone", 0)),
    ]);
    let mut worlds = Worlds::default();
    // Reserve one visit per physical address and one morph target check
    // for each resolved particle. A repeated scan cannot fit this budget.
    worlds
        .charge_addresses(8_000_000 - parts["arm"].points.len() - 3)
        .unwrap();
    let index = Addresses::new(&groups, &products, &mut worlds).unwrap();
    for (name, group) in &groups {
        let mut p = index
            .prepare(group, &axes(), &doc, product, &[0], &mut worlds)
            .unwrap();
        let before = p.observe(0, None, &mut worlds).unwrap();
        let after = p.observe(0, Some(&[0., 0., 0.5, 0.]), &mut worlds).unwrap();
        assert_eq!(
            before.branch != after.branch,
            matches!(name.as_str(), "front" | "tilt")
        );
        assert_eq!(after.points[name].is_none(), name == "missing");
    }
    assert!(worlds.charge_addresses(1).is_err());
}

#[test]
fn same_named_particles_in_different_representations_never_share_offsets() {
    let doc = assembly();
    let source = doc.compile("solid").unwrap();
    let mut other = source.clone();
    let SourceMap::Surface { parts } = &mut other.locations else {
        panic!("missing surface")
    };
    parts.get_mut("arm").unwrap().points.reverse();
    let products = BTreeMap::from([
        (String::from("solid"), source),
        (String::from("second"), other),
    ]);
    let mut second = group("b", "center", 0);
    second.rep = "second".into();
    let groups = BTreeMap::from([
        (String::from("a"), group("a", "center", 0)),
        (String::from("b"), second),
    ]);
    let mut worlds = Worlds::default();
    let index = Addresses::new(&groups, &products, &mut worlds).unwrap();
    let a = index
        .prepare(
            &groups["a"],
            &axes(),
            &doc,
            &products["solid"],
            &[0],
            &mut worlds,
        )
        .unwrap();
    let b = index
        .prepare(
            &groups["b"],
            &axes(),
            &doc,
            &products["second"],
            &[0],
            &mut worlds,
        )
        .unwrap();
    let particle = |pose: &super::Prepared<'_>| match &pose.parts[0].pins[0].1 {
        super::binding::Pin::Particle(i) => *i,
        _ => panic!("missing address"),
    };
    assert_ne!(particle(&a), particle(&b));
    // A different product cannot borrow a cached offset under a stale key.
    assert!(index
        .prepare(
            &groups["a"],
            &axes(),
            &doc,
            &products["second"],
            &[0],
            &mut worlds
        )
        .is_err());
}

#[test]
fn only_particle_reads_pay_for_sparse_morph_lookup() {
    let doc = assembly();
    let product = doc.compile("solid").unwrap();
    let sample = group("a", "edge", 0);
    let mut joint = sample.clone();
    joint.markers.get_mut("a").unwrap().particle = None;
    let gone = group("a", "gone", 0);
    let mut worlds = Worlds::default();
    let mut work = |g: &Group| {
        super::prepare(g, &axes(), &doc, &product, &[0], &mut worlds)
            .unwrap()
            .work()
    };
    assert_eq!(work(&joint), work(&gone));
    assert!(work(&sample) > work(&joint));
}
