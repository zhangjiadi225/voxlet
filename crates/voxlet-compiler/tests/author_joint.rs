use serde_json::{json, Value};
use voxlet_compiler::entity::{Compilation, Document, Edit, Lock, Representation, SourceMap};
use voxlet_compiler::pipelines::surface::{JointBinding, SurfaceModel};

fn lever() -> Document {
    serde_json::from_value(json!({
        "schema_version": 5, "entity_id": "lever",
        "parts": {
            "base": {"role":"base"},
            "stand": {"role":"stand"},
            "arm": {"parent":"base", "role":"arm", "limits_deg":[-60,60]},
            "tip": {"parent":"arm", "role":"tip"}
        },
        "actions":{"turn":{"beats_ms":[0,200,600],"angles_deg":{"arm":[0,35,0]}}},
        "representations":{"solid":{"kind":"surface","spacing":1,"nodes":{
            "base":{"offset":[10,0,0]},
            "stand":{"offset":[20,0,0],"patches":{"marker":{
                "center":[1,0,0],"rotation_deg":[0,0,90],"material":{"rgb":[10,20,30]},
                "shape":{"kind":"points","points":{
                    "pin":{"pos":[2,0,0],"normal":[0,0,1],"radius":0.3}
                }}
            }}},
            "arm":{"offset":[3,0,0],"axis":[0,0,1],"anchors":{"notch":[4,0,0]},"patches":{
                "plate":{"center":[2,0,0],"material":{"rgb":[40,50,60]},"shape":{"kind":"plane","size":[2,2]}}
            }},
            "tip":{"offset":[6,0,0],"patches":{
                "cap":{"material":{"rgb":[60,70,80]},"shape":{"kind":"plane","size":[2,2]}}
            }}
        }}}
    })).unwrap()
}

fn surface(doc: &Document) -> &SurfaceModel {
    let Representation::Surface(model) = &doc.representations["solid"] else {
        panic!()
    };
    model
}

fn joint(mut fields: Value) -> Edit {
    fields["op"] = json!("set_joint");
    fields["part"] = json!("arm");
    serde_json::from_value(fields).unwrap()
}

#[test]
fn rebase_preserves_rest_and_replays_without_retained_draws() {
    let doc = lever();
    let edit = joint(json!({
        "parent":"stand","pivot":[-2,0,0],"axis":[0,1,0],"limits_deg":[-40,40]
    }));
    let edits = [edit];
    let (next, incremental) = Compilation::new(&doc)
        .unwrap()
        .edited(&doc, [("solid", edits.as_slice())])
        .unwrap();
    let replayed: Vec<Edit> = serde_json::from_slice(&serde_json::to_vec(&edits).unwrap()).unwrap();
    let (accepted, cold) = Compilation::replay(&doc, [("solid", replayed.as_slice())]).unwrap();
    assert_eq!(next.revision().unwrap(), accepted.revision().unwrap());
    assert_eq!(
        incremental.archive(&next).unwrap().files,
        cold.archive(&accepted).unwrap().files
    );

    let nodes = &surface(&next).nodes;
    assert_eq!(next.parts["arm"].parent.as_deref(), Some("stand"));
    assert_eq!(next.parts["arm"].limits_deg, Some([-40., 40.]));
    assert_eq!(nodes["arm"].offset, [-2., 0., 0.]);
    assert_eq!(nodes["arm"].axis, Some([0., 1., 0.]));
    assert_eq!(next.actions["turn"].angles_deg["arm"], [0., 35., 0.]);
    let product = incremental.product("solid").unwrap();
    let SourceMap::Surface { parts } = &product.locations else {
        panic!()
    };
    // Arm origin moves from 13 to 18. Its artwork, anchor and child stay at 15, 17 and 19.
    assert_eq!(parts["arm"].rest_origin, [18., 0., 0.]);
    assert_eq!(nodes["arm"].patches["plate"].center, [-3., 0., 0.]);
    assert_eq!(parts["arm"].anchors["notch"], [-1., 0., 0.]);
    assert_eq!(parts["tip"].rest_origin, [19., 0., 0.]);
    let bones = &product.bundle.rigs[0].bones;
    let arm = bones.iter().find(|bone| bone.id == "arm").unwrap();
    assert_eq!(bones[arm.parent_index.unwrap() as usize].id, "stand");
}

#[test]
fn omitted_fields_survive_round_trip_and_explicit_null_clears() {
    let doc = lever();
    let edit = joint(json!({"axis":[1,0,0]}));
    let wire = serde_json::to_value(edit).unwrap();
    assert!(wire.get("parent").is_none() && wire.get("limits_deg").is_none());
    let kept = doc
        .edited("solid", &[serde_json::from_value(wire).unwrap()])
        .unwrap();
    assert_eq!(kept.parts["arm"].parent.as_deref(), Some("base"));
    assert_eq!(kept.parts["arm"].limits_deg, Some([-60., 60.]));
    let clear = joint(json!({"parent":null,"limits_deg":null}));
    let wire = serde_json::to_value(clear).unwrap();
    assert_eq!(wire.get("parent"), Some(&Value::Null));
    assert_eq!(wire.get("limits_deg"), Some(&Value::Null));
    let detached = kept
        .edited("solid", &[serde_json::from_value(wire).unwrap()])
        .unwrap();
    assert_eq!(detached.parts["arm"].parent, None);
    assert_eq!(detached.parts["arm"].limits_deg, None);
    assert_eq!(surface(&detached).nodes["arm"].offset, [13., 0., 0.]);
    assert_eq!(
        surface(&detached).nodes["arm"].patches["plate"].center,
        [2., 0., 0.]
    );
    assert!(
        serde_json::from_value::<Edit>(json!({"part":"arm","op":"set_joint","axis":null})).is_err()
    );
}

#[test]
fn pivot_uses_current_rotated_source_point_and_rejects_erased_points() {
    let doc = lever();
    let pivot = joint(json!({"pivot_point":{"part":"stand","patch":"marker","point_id":"pin"}}));
    let moved = serde_json::from_value(
        json!({"op":"move_patch","part":"stand","patch":"marker","delta":[2,0,0]}),
    )
    .unwrap();
    let next = doc.edited("solid", &[moved, pivot.clone()]).unwrap();
    let [x, y, z] = surface(&next).nodes["arm"].offset;
    assert!((x - 13.).abs() < 1e-5 && (y - 2.).abs() < 1e-5 && z == 0.);
    let erased = serde_json::from_value(json!({
        "op":"draw","part":"stand","patch":"marker","stroke":{
            "id":"hide","region":{"kind":"point","id":"pin"},"effect":{"kind":"erase"}
        }
    }))
    .unwrap();
    assert!(doc
        .edited("solid", &[erased, pivot])
        .unwrap_err()
        .contains("erased"));
}

#[test]
fn joint_stops_at_locks_invalid_tracks_and_ambiguous_bindings() {
    let doc = lever();
    for invalid in [
        json!({}),
        json!({"parent":"base"}),
        json!({"parent":"tip"}),
        json!({"parent":"missing"}),
        json!({"limits_deg":[-10,10]}),
        json!({"limits_deg":[1,60]}),
        json!({"axis":[0,0,0]}),
        json!({"pivot":[0,0,0],"pivot_point":{"part":"stand","patch":"marker","point_id":"pin"}}),
        json!({"pivot_point":{"part":"stand","patch":"marker","point_id":"unknown"}}),
    ] {
        assert!(doc.edited("solid", &[joint(invalid)]).is_err());
    }
    let edits = [joint(json!({"pivot":[0,0,0]}))];
    for name in ["arm", "tip"] {
        let mut locked = doc.clone();
        locked
            .parts
            .get_mut(name)
            .unwrap()
            .locked
            .insert(Lock::Motion);
        assert!(locked
            .edited("solid", &edits)
            .unwrap_err()
            .contains("locked"));
    }
    let mut blended = doc.clone();
    let Representation::Surface(model) = blended.representations.get_mut("solid").unwrap() else {
        panic!()
    };
    model.nodes.get_mut("tip").unwrap().binding = JointBinding::Blend {
        start: [-2., 0., 0.],
        end: [2., 0., 0.],
    };
    assert!(blended
        .edited("solid", &edits)
        .unwrap_err()
        .contains("rigid"));
    let mut other = doc.clone();
    other
        .representations
        .insert("other".into(), doc.representations["solid"].clone());
    assert!(other
        .edited("solid", &edits)
        .unwrap_err()
        .contains("single"));
}

#[test]
fn cannot_move_an_ordinary_child_out_of_a_socket_option() {
    let mut doc = lever();
    doc.sockets.insert(
        "mount".into(),
        serde_json::from_value(json!({
            "parent":"base","options":{"on":"arm"},"default":"on"
        }))
        .unwrap(),
    );
    let edit =
        serde_json::from_value(json!({"part":"tip","op":"set_joint","parent":"base"})).unwrap();
    assert!(doc.edited("solid", &[edit]).unwrap_err().contains("socket"));
}

#[test]
fn chain_keeps_one_surface_and_blends_only_adjacent_links_in_rest_space() {
    let mut doc = lever();
    let Representation::Surface(model) = doc.representations.get_mut("solid").unwrap() else {
        panic!()
    };
    let tip = model.nodes.get_mut("tip").unwrap();
    let points: serde_json::Map<_, _> = (-2..=2)
        .map(|i| {
            (
                i.to_string(),
                json!({"pos":[i*2,0,0],"normal":[0,0,1],"radius":0.2}),
            )
        })
        .collect();
    tip.patches.get_mut("cap").unwrap().shape =
        serde_json::from_value(json!({"kind":"points","points":points})).unwrap();
    tip.binding = JointBinding::Chain {
        start: [-4., 0., 0.],
        end: [4., 0., 0.],
    };
    let built = doc.encode("solid").unwrap().decode().unwrap();
    let world = &built.bundle;
    let tip = world
        .surfels
        .iter()
        .find(|a| a.id.ends_with(".tip"))
        .unwrap();
    let skin = tip.skin.as_ref().unwrap();
    let names: Vec<_> = skin
        .joint_palette
        .iter()
        .map(|i| world.rigs[0].bones[*i as usize].id.as_str())
        .collect();
    assert_eq!(names, ["base", "arm", "tip"]);
    let binding = world
        .surfel_bindings
        .iter()
        .find(|b| b.surfel_id == tip.id)
        .unwrap();
    let offsets: Vec<_> = binding
        .inverse_bind_matrices
        .iter()
        .map(|m| m[12])
        .collect();
    assert_eq!(offsets, [9., 6., 0.]);
    assert_eq!(tip.points.len(), 5);
    for (i, &word) in tip.points.iter().enumerate() {
        let x = tip.unpack_point(word).pos[0];
        let p = tip.unpack_skin_influence(i).unwrap();
        let mut weights = [0.; 3];
        for (j, w) in p.joints.into_iter().zip(p.weights) {
            weights[usize::from(j)] += w;
        }
        assert_eq!(weights[0] * weights[2], 0.);
        assert!((weights[1] + 2. * weights[2] - (x + 4.) / 4.).abs() < 0.003);
    }
    let Representation::Surface(model) = doc.representations.get_mut("solid").unwrap() else {
        panic!()
    };
    model.nodes.get_mut("tip").unwrap().binding = JointBinding::Chain {
        start: [0.; 3],
        end: [12., 0., 0.],
    };
    assert!(doc
        .encode("solid")
        .err()
        .unwrap()
        .contains("no particles blend"));
    let Representation::Surface(model) = doc.representations.get_mut("solid").unwrap() else {
        panic!()
    };
    model.nodes.get_mut("arm").unwrap().binding = JointBinding::Chain {
        start: [0.; 3],
        end: [4., 0., 0.],
    };
    assert!(doc.encode("solid").err().unwrap().contains("grandparent"));
}
