use serde_json::json;
use voxlet_compiler::entity::{Document, SourceMap, REST};
use voxlet_compiler::pipelines::surface::Shape;
use voxlet_format::{BoneVisual, VoxletAssetPack, VoxletLimits, VoxletWorldBundle};

fn spindle() -> Document {
    serde_json::from_value(json!({
        "schema_version":5, "entity_id":"spindle",
        "parts":{"rim":{"role":"wheel"},"axle":{"parent":"rim","role":"shaft"}},
        "actions":{"turn":{"beats_ms":[0,200,600],"angles_deg":{"axle":[0,90,0]}}},
        "representations":{"solid":{"kind":"surface","spacing":0.4,
            "nodes":{"rim":{"patches":{"ring":{"material":{"rgb":[10,20,30]},
                "shape":{"kind":"revolve","profile":[[6,0],[15,0],[15,4],[6,4],[6,0]]}}}},
            "axle":{"offset":[0.8,0,2],"axis":[0,0,1],"anchors":{"end":[0,0,4]},"patches":{
                "cylinder":{"material":{"rgb":[200,150,100]},"shape":{"kind":"cylinder","radius":5,"height":8}},
                "mark":{"center":[0,0,4.1],"material":{"rgb":[255,255,255]},"shape":{"kind":"points","points":{
                    "dot":{"pos":[2,0,0],"normal":[0,0,1],"radius":0.3}
                }}}
            }}}}}
    })).unwrap()
}

#[test]
fn particle_only_geometry_retains_source_addresses_through_lod_order_and_v6() {
    let doc = spindle();
    let encoded = doc.encode("solid").unwrap();
    assert_eq!(encoded.preview, doc.encode("solid").unwrap().preview);
    let limits = VoxletLimits::default();
    let world = VoxletWorldBundle::decode_vxc(&encoded.preview, &limits).unwrap();
    let pack = VoxletAssetPack::decode_vxpack(&encoded.pack, &limits).unwrap();
    assert!(
        world.bricks.is_empty()
            && world.cards.is_empty()
            && world.placed_cards.is_empty()
            && world.chunks.is_empty()
    );
    assert_eq!(world.surfels, pack.surfels);
    assert!(pack.cards.is_empty() && pack.bricks.is_empty());
    assert_eq!(world.surfel_bindings.len(), 2);
    let rig = &world.rigs[0];
    assert!(rig
        .bones
        .iter()
        .all(|b| matches!(b.visual, BoneVisual::Empty)));
    assert_eq!(rig.bones[1].parent_index, Some(0));
    assert_eq!(rig.clips[1].tracks[0].bone_id, "axle");
    assert_eq!(encoded.report.clip_ids, [REST, "turn"]);
    let SourceMap::Surface { parts } = serde_json::from_slice(&encoded.locations).unwrap() else {
        panic!()
    };
    let rim = &world.surfels[0];
    assert!(rim.lod_levels.len() > 1);
    assert_eq!(parts["rim"].points.len(), rim.points.len());
    for (&word, a) in rim.points.iter().zip(&parts["rim"].points) {
        let p = rim.unpack_point(word);
        let [x, y, z] = p.pos;
        let r = x.hypot(y);
        let radial = (x * p.normal[0] + y * p.normal[1]) / r;
        assert!((5.999..=15.001).contains(&r) && (-0.001..=4.001).contains(&z));
        assert_eq!(p.rgb, [10, 20, 30]);
        match a.section {
            0 => assert!(z.abs() < 0.001 && p.normal[2] < -0.99),
            1 => assert!((r - 15.).abs() < 0.001 && radial > 0.99),
            2 => assert!((z - 4.).abs() < 0.001 && p.normal[2] > 0.99),
            3 => assert!((r - 6.).abs() < 0.001 && radial < -0.99),
            _ => panic!(),
        }
    }
    assert_eq!(parts["axle"].rest_origin, [0.8, 0., 2.]);
    assert_eq!(
        world.surfel_bindings[1].root_bone_id.as_deref(),
        Some("axle")
    );
    assert!(!world.surfels[1].is_skinned());
}

#[test]
fn reject_degenerate_sources_and_excessive_allocations_before_sampling() {
    let mut doc = spindle();
    let voxlet_compiler::entity::Representation::Surface(m) =
        doc.representations.get_mut("solid").unwrap()
    else {
        panic!()
    };
    m.spacing = f32::MIN_POSITIVE;
    assert!(doc.compile("solid").unwrap_err().contains("budget"));
    let voxlet_compiler::entity::Representation::Surface(m) =
        doc.representations.get_mut("solid").unwrap()
    else {
        panic!()
    };
    m.spacing = 1.;
    m.nodes
        .get_mut("rim")
        .unwrap()
        .patches
        .get_mut("ring")
        .unwrap()
        .shape = Shape::Plane { size: [2., 0.] };
    assert!(doc.compile("solid").is_err());
}

use voxlet_compiler::entity::{Compilation, Edit, Lock, Representation};
use voxlet_compiler::pipelines::surface::{
    probes::{Detail, Target},
    SurfaceModel,
};
fn surface(doc: &Document) -> &SurfaceModel {
    let Representation::Surface(model) = &doc.representations["solid"] else {
        panic!()
    };
    model
}
fn ring() -> Target {
    Target {
        part: "rim".into(),
        patch: "ring".into(),
    }
}
fn shaft() -> Target {
    Target {
        part: "axle".into(),
        patch: "cylinder".into(),
    }
}
fn draw(section: usize, effect: serde_json::Value) -> Edit {
    serde_json::from_value(json!({"op":"draw","part":"rim","patch":"ring","stroke":{
        "id":"band","region":{"kind":"band","section":section,"u":[0,1],"v":[0.25,0.75]},"effect":effect
    }})).unwrap()
}

#[test]
fn pick_and_replay_a_band_with_no_bleed_after_density_change() {
    let doc = spindle();
    let edit = draw(1, json!({"kind":"paint","material":{"rgb":[0,32,240]}}));
    let doc = doc.edited("solid", &[edit]).unwrap();
    for spacing in [0.33, 0.68] {
        let resample = serde_json::from_value(
            json!({"op":"resample","part":"rim","patch":"ring","spacing":spacing}),
        )
        .unwrap();
        let d = doc.edited("solid", &[resample]).unwrap();
        let packed = d.encode("solid").unwrap().decode().unwrap();
        let hit = packed
            .pick([30., 0., 2.], [-1., 0., 0.], Detail::Full)
            .unwrap()
            .unwrap();
        assert_eq!(
            (&*hit.part, &*hit.patch, hit.section, hit.rgb),
            ("rim", "ring", 1, [0, 32, 240])
        );
        let asset = &packed.bundle.surfels[0];
        let SourceMap::Surface { parts } = &packed.locations else {
            panic!()
        };
        for (&word, a) in asset.points.iter().zip(&parts["rim"].points) {
            let should_paint = a.section == 1 && (0.25..=0.75).contains(&a.uv[1]);
            assert_eq!(asset.unpack_point(word).rgb == [0, 32, 240], should_paint);
        }
        assert!(
            packed
                .section([0., 0., 2.], [0., 0., 1.], Detail::Full)
                .unwrap()["rim"]["ring"]
                > 0
        );
    }
}

#[test]
fn design_gap_decoded_centers_open_space_and_missing_surface_are_distinct() {
    let doc = spindle();
    let product = doc.encode("solid").unwrap().decode().unwrap();
    let fit = surface(&doc)
        .fit(&product, &ring(), &shaft(), Detail::Full)
        .unwrap();
    assert!((fit.design_gap - 0.2).abs() < 0.0001);
    assert!((fit.sampled_gap.unwrap() - 0.2).abs() < 0.01);
    let move_axle=serde_json::from_value(json!({"op":"move_patch","part":"axle","patch":"cylinder","delta":fit.correction(0.6).unwrap()})).unwrap();
    let corrected = doc.edited("solid", &[move_axle]).unwrap();
    let product = corrected.encode("solid").unwrap().decode().unwrap();
    let fit = surface(&corrected)
        .fit(&product, &ring(), &shaft(), Detail::Full)
        .unwrap();
    assert!((fit.design_gap - 0.6).abs() < 0.0001);
    assert!(fit.sampled_gap.unwrap() > 0.59);
    assert_eq!(fit.blocked_rays, 0, "{fit:?}");
    let cover = surface(&corrected)
        .coverage(&product, &ring(), Detail::Full)
        .unwrap();
    assert!(cover.fraction > 0.99, "{cover:?}");
    let damaged = corrected
        .edited("solid", &[draw(1, json!({"kind":"erase"}))])
        .unwrap();
    let product = damaged.encode("solid").unwrap().decode().unwrap();
    let missing = surface(&damaged)
        .coverage(&product, &ring(), Detail::Full)
        .unwrap();
    assert!(missing.fraction < cover.fraction - 0.05 && missing.first_miss.is_some());
    let cap = serde_json::from_value(
        json!({"op":"add_patch","part":"rim","patch":"plug","source":{
        "center":[0,0,2],"material":{"rgb":[0,0,0]},"shape":{"kind":"plane","size":[14,14]}}}),
    )
    .unwrap();
    let plugged = corrected.edited("solid", &[cap]).unwrap();
    let product = plugged.encode("solid").unwrap().decode().unwrap();
    let fit = surface(&plugged)
        .fit(&product, &ring(), &shaft(), Detail::Full)
        .unwrap();
    assert!(fit.design_gap > 0.59);
    assert_eq!(fit.blockers["rim/plug"], fit.tested_rays);
    assert!(surface(&plugged)
        .coverage(
            &product,
            &Target {
                part: "axle".into(),
                patch: "mark".into()
            },
            Detail::Full
        )
        .is_err());
}

#[test]
fn coarse_detail_preserves_the_face_and_thin_overlaid_patch_after_packing() {
    use voxlet_compiler::{
        entity::Representation,
        pipelines::surface::probes::{Detail, Target},
    };
    let doc: Document = serde_json::from_value(json!({
        "schema_version":5,"entity_id":"panel","parts":{"plate":{"role":"housing"}},
        "representations":{"solid":{"kind":"surface","spacing":0.83,"nodes":{"plate":{"patches":{
            "housing":{"material":{"rgb":[255,255,255]},"shape":{"kind":"box","size":[57,31,37]}},
            "inset":{"center":[0,-15,0],"material":{"rgb":[10,20,30]},"shape":{"kind":"box","size":[45,6,20]}},
            "trim":{"center":[0,-18.5,3],"material":{"rgb":[180,40,20]},"shape":{"kind":"plane","size":[44,0.5]}}
        }}}}}
    })).unwrap();
    let product = doc.encode("solid").unwrap().decode().unwrap();
    let tiers = &product.bundle.surfels[0].lod_levels;
    assert!(tiers[0].count * 2 < tiers.last().unwrap().count);
    let Representation::Surface(model) = &doc.representations["solid"] else {
        panic!()
    };
    for patch in ["housing", "inset", "trim"] {
        let target = Target {
            part: "plate".into(),
            patch: patch.into(),
        };
        for detail in [Detail::Coarse, Detail::Full] {
            let result = model.coverage(&product, &target, detail).unwrap();
            assert_eq!(result.missed, 0, "{patch}/{detail:?} {result:?}");
        }
    }
}

#[test]
fn explicit_tiers_cover_both_walls_and_a_small_detail_and_keep_source_ids() {
    let mut points = serde_json::Map::new();
    for y in 0..64 {
        for x in 0..80 {
            for sign in [-1, 1] {
                points.insert(
                    format!("p{sign}_{y}_{x}"),
                    json!({
                        "pos":[x,y,sign as f32 * 0.05],"normal":[0,0,sign],"radius":0.85
                    }),
                );
            }
        }
    }
    let doc: Document = serde_json::from_value(json!({
        "schema_version":5,"entity_id":"panels","parts":{"panel":{"role":"plate"}},
        "representations":{"space":{"kind":"surface","spacing":1,"nodes":{"panel":{"patches":{
          "faces":{"material":{"rgb":[24,34,42]},"shape":{"kind":"points","points":points}},
          "detail":{"material":{"rgb":[255,0,0]},"shape":{"kind":"points","points":{
            "pin":{"pos":[2,3,0.1],"normal":[0,0,1],"radius":0.02}
          }}}
        }}}}}
    }))
    .unwrap();
    let product = doc.encode("space").unwrap().decode().unwrap();
    let asset = &product.bundle.surfels[0];
    let SourceMap::Surface { parts } = product.locations else {
        unreachable!()
    };
    let map = &parts["panel"];
    assert!(asset.lod_levels.len() >= 3);
    assert!(asset.lod_levels[0].count < 6000);
    assert_eq!(asset.point_count(), 10241);
    for tier in &asset.lod_levels {
        let mut cells = std::collections::BTreeSet::new();
        let mut pin = false;
        for (address, &point) in map
            .points
            .iter()
            .zip(&asset.points)
            .take(tier.count as usize)
        {
            let patch = &map.patches[address.patch as usize];
            let id = &map.point_ids[patch][address.section as usize];
            let p = asset.unpack_point(point);
            if id == "pin" {
                assert_eq!(p.rgb, [255, 0, 0]);
                pin = true;
            } else {
                let sign = if p.normal[2] > 0. { 1 } else { -1 };
                let [x, y, _] = p.pos.map(|v| v.round() as i32);
                assert_eq!(id, &format!("p{sign}_{y}_{x}"));
                cells.insert((x / 8, y / 8, sign));
            }
        }
        assert!(pin);
        assert_eq!(cells.len(), 160);
    }
}

#[test]
fn part_reuse_keeps_the_cold_bytes_and_respects_compiler_versions() {
    use voxlet_compiler::{
        entity::{Compilation, Edit},
        media::storage::ScratchDir,
    };
    let root = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let doc = spindle();
    let base = Compilation::new(&doc).unwrap();
    assert_eq!(base.work().rebuilt_surface_parts["solid"], ["axle", "rim"]);
    let mut index = base.materialize(&doc, root.path()).unwrap();
    let open = Compilation::reopen(&doc, root.path(), &index).unwrap();
    assert_eq!(open.work().reused_representations, ["solid"]);
    let edits: Vec<Edit> = serde_json::from_value(json!([
        {"op":"move_patch","part":"axle","patch":"mark","delta":[0,0,0.2]},
        {"op":"add_point","part":"axle","patch":"mark","point_id":"second",
         "point":{"pos":[1,1,0],"normal":[0,0,1],"radius":0.2}}
    ]))
    .unwrap();
    let (doc2, updated) = open.edited(&doc, [("solid", edits.as_slice())]).unwrap();
    assert_eq!(updated.work().rebuilt_surface_parts["solid"], ["axle"]);
    assert!(updated.work().updated_surface_tracks.is_empty());
    assert_eq!(updated.work().reused_surface_parts["solid"], ["rim"]);
    assert_eq!(
        updated.artifacts(),
        Compilation::new(&doc2).unwrap().artifacts()
    );
    assert!(updated.materialize(&doc, root.path()).is_err());
    assert!(updated.edited(&doc, [("solid", edits.as_slice())]).is_err());
    let angle: Edit = serde_json::from_value(
        json!({"op":"angle","part":"axle","action":"turn","beat":1,"degrees":58}),
    )
    .unwrap();
    let (doc3, rotated) = updated
        .edited(&doc2, [("solid", std::slice::from_ref(&angle))])
        .unwrap();
    assert!(rotated.work().rebuilt_surface_parts.is_empty());
    assert_eq!(rotated.work().updated_surface_tracks, ["solid"]);
    assert_eq!(
        rotated.work().reused_surface_parts["solid"],
        ["axle", "rim"]
    );
    assert_eq!(
        rotated.artifacts(),
        Compilation::new(&doc3).unwrap().artifacts()
    );
    index
        .representations
        .get_mut("solid")
        .unwrap()
        .asset
        .as_mut()
        .unwrap()
        .compiler_version = 0;
    let invalidated = Compilation::reopen(&doc, root.path(), &index).unwrap();
    assert_eq!(invalidated.work().rebuilt_surface_parts["solid"].len(), 2);
    assert_eq!(invalidated.artifacts(), base.artifacts());
}

#[test]
fn track_updates_retain_static_bytes_and_mixed_edits_rebuild_the_changed_part() {
    use voxlet_compiler::entity::Compilation;
    let doc = spindle();
    let base = Compilation::new(&doc).unwrap();
    let add: Edit = serde_json::from_value(json!({
        "op":"animate","part":"axle","action":"return","looped":true,
        "beats_ms":[0,150,300],"angles_deg":[0,31.125,0]
    }))
    .unwrap();
    let (next, updated) = base.edited(&doc, [("solid", &[add][..])]).unwrap();
    assert_eq!(updated.work().updated_surface_tracks, ["solid"]);
    let output = updated.archive(&next).unwrap();
    assert!(output.files == next.archive(None).unwrap().files);
    let rep = &output.report.representations["solid"];
    assert_eq!(rep.clip_ids, [REST, "return", "turn"]);
    let path = &rep.asset.as_ref().unwrap().locations_path;
    assert!(output.files[path] == doc.encode("solid").unwrap().locations);
    let original = &base.product("solid").unwrap().bundle;
    let current = &updated.product("solid").unwrap().bundle;
    assert_eq!(original.rigs[0].clips.len(), 2);
    assert_eq!(original.surfels, current.surfels);
    let edits: Vec<Edit> = serde_json::from_value(json!([
        {"op":"angle","part":"axle","action":"return","beat":1,"degrees":-19.25},
        {"op":"draw","part":"axle","patch":"mark","stroke":{
            "id":"highlight","region":{"kind":"point","id":"dot"},
            "effect":{"kind":"paint","material":{"rgb":[40,128,160]}}}}
    ]))
    .unwrap();
    let (painted, build) = updated
        .edited(&next, [("solid", edits.as_slice())])
        .unwrap();
    assert!(build.work().updated_surface_tracks.is_empty());
    assert_eq!(build.work().rebuilt_surface_parts["solid"], ["axle"]);
    assert_eq!(build.work().reused_surface_parts["solid"], ["rim"]);
    assert!(build.archive(&painted).unwrap().files == painted.archive(None).unwrap().files);
    assert_ne!(
        build.product("solid").unwrap().bundle.surfels,
        current.surfels
    );
}

#[test]
fn driver_edits_check_both_owners_and_representation_scope() {
    let mut doc = spindle();
    doc.representations
        .insert("other".into(), doc.representations["solid"].clone());
    doc.params.insert(
        "tilt".into(),
        serde_json::from_value(json!({
            "kind":"scalar","default_value":0.0,"min":0.0,"max":1.0
        }))
        .unwrap(),
    );
    let upsert = |part: &str, target: &str, rep: Option<&str>| -> Edit {
        serde_json::from_value(json!({
            "op":"upsert_driver","part":part,"driver_id":"tilt","spec":{
                "rep":rep,"scope":"actor_pose","input":{"kind":"param","param":"tilt"},
                "target":{"kind":"bone_angle","part":target,"axis":[0,0,1]},
                "samples":[{"input":0,"value":{"kind":"scalar","value":0}},
                           {"input":1,"value":{"kind":"scalar","value":10}}]
            }
        }))
        .unwrap()
    };
    let remove = |part: &str| -> Edit {
        serde_json::from_value(json!({"op":"remove_driver","part":part,"driver_id":"tilt"}))
            .unwrap()
    };
    let shared = doc
        .edited("solid", &[upsert("axle", "axle", None)])
        .unwrap();
    assert!(shared
        .edited("other", &[remove("axle")])
        .unwrap()
        .drivers
        .is_empty());
    let mut locked = doc.clone();
    locked
        .parts
        .get_mut("axle")
        .unwrap()
        .locked
        .insert(Lock::Motion);
    assert_rejected_by_all_edit_paths(
        &locked,
        [
            upsert("rim", "axle", Some("solid")),
            upsert("axle", "axle", Some("solid")),
        ],
    );
    let mut doc = doc
        .edited("solid", &[upsert("axle", "axle", Some("solid"))])
        .unwrap();
    assert!(doc.edited("solid", &[remove("axle")]).is_ok());
    assert!(doc.edited("other", &[remove("axle")]).is_err());
    assert!(doc
        .edited("other", &[upsert("axle", "axle", Some("other"))])
        .is_err());
    assert!(doc
        .edited("solid", &[upsert("axle", "axle", Some("other"))])
        .is_err());
    assert!(doc
        .edited("solid", &[upsert("axle", "axle", None)])
        .is_err());

    let change_param: Edit = serde_json::from_value(json!({
        "op":"upsert_param","part":"rim","name":"tilt",
        "spec":{"kind":"scalar","default_value":0.6,"min":0.0,"max":1.0}
    }))
    .unwrap();
    let key_param: Edit = serde_json::from_value(json!({
        "op":"animate","part":"rim","action":"turn","beats_ms":[0,200,600],
        "angles_deg":[0,0,0],"param_tracks":{"tilt":[{"ms":0,"value":0.6}]}
    }))
    .unwrap();
    for rep in doc.representations.values_mut() {
        let Representation::Surface(surface) = rep else {
            unreachable!()
        };
        surface.nodes.get_mut("rim").unwrap().axis = Some([0., 0., 1.]);
    }
    doc.edited("solid", &[change_param.clone(), key_param.clone()])
        .unwrap();
    doc.parts
        .get_mut("axle")
        .unwrap()
        .locked
        .insert(Lock::Motion);
    assert_rejected_by_all_edit_paths(
        &doc,
        [
            change_param,
            key_param,
            upsert("rim", "rim", Some("solid")),
            remove("rim"),
            remove("axle"),
        ],
    );
}

fn assert_rejected_by_all_edit_paths(doc: &Document, edits: impl IntoIterator<Item = Edit>) {
    let base = Compilation::new(doc).unwrap();
    for edit in edits {
        let ops = std::slice::from_ref(&edit);
        assert!(doc.edited("solid", ops).is_err(), "{edit:?}");
        assert!(base.edited(doc, [("solid", ops)]).is_err(), "{edit:?}");
        assert!(
            Compilation::replay(doc, [("solid", ops)]).is_err(),
            "{edit:?}"
        );
    }
}

#[test]
fn morph_edits_cannot_reassign_or_remove_a_locked_owners_target() {
    let mut doc = spindle();
    let Representation::Surface(model) = doc.representations.get_mut("solid").unwrap() else {
        panic!()
    };
    let mark = model.nodes["axle"].patches["mark"].clone();
    model
        .nodes
        .get_mut("rim")
        .unwrap()
        .patches
        .insert("mark".into(), mark);
    let mut target = json!({
        "part":"axle","base_geometry_revision":"initial",
        "deltas":[{"address":{"kind":"named","patch":"mark","point_id":"dot"},"pos_delta":[0,1,0]}]
    });
    model.morph_targets.insert(
        "tip".into(),
        serde_json::from_value(target.clone()).unwrap(),
    );
    let remove = |part: &str| -> Edit {
        serde_json::from_value(json!({"op":"remove_morph_target","part":part,"name":"tip"}))
            .unwrap()
    };
    assert!(doc.edited("solid", &[remove("axle")]).is_ok());
    doc.parts
        .get_mut("axle")
        .unwrap()
        .locked
        .insert(Lock::Shape);
    target["base_geometry_revision"] = json!(doc.revision().unwrap());
    let spoofed = serde_json::from_value(json!({
        "op":"upsert_morph_target","part":"rim","name":"new_tip","spec":target
    }))
    .unwrap();
    target["part"] = json!("rim");
    let replace = serde_json::from_value(json!({
        "op":"upsert_morph_target","part":"rim","name":"tip","spec":target
    }))
    .unwrap();
    assert_rejected_by_all_edit_paths(&doc, [spoofed, replace, remove("rim"), remove("axle")]);
}

#[test]
fn sparse_morph_targets_compile_by_stable_point_id_across_lod_reorder() {
    let mut doc = spindle();
    let Representation::Surface(model) = doc.representations.get_mut("solid").unwrap() else {
        panic!()
    };
    model.morph_targets.insert(
        "tip_shift".into(),
        serde_json::from_value(json!({
            "base_geometry_revision": "rev0",
            "part": "axle",
            "deltas": [{
                "address": {"kind":"named","patch":"mark","point_id":"dot"},
                "pos_delta": [0.0, 0.0, 1.5],
                "normal_delta": [0.0, 0.0, 0.0],
                "radius_delta": 0.1
            }],
            "critical_points": [{"kind":"named","patch":"mark","point_id":"dot"}]
        }))
        .unwrap(),
    );
    let stale: Edit = serde_json::from_value(json!({
        "op":"upsert_morph_target","part":"axle","name":"other",
        "spec":model.morph_targets["tip_shift"]
    }))
    .unwrap();
    assert!(doc
        .edited("solid", &[stale])
        .unwrap_err()
        .contains("base_geometry_revision"));
    let encoded = doc.encode("solid").unwrap();
    assert_eq!(
        u16::from_le_bytes([encoded.preview[4], encoded.preview[5]]),
        voxlet_format::VXC_SCHEMA_VERSION_V6
    );
    let decoded = encoded.decode().unwrap();
    let axle = decoded
        .bundle
        .surfels
        .iter()
        .find(|s| s.id.ends_with(".axle"))
        .unwrap();
    let table = axle.morph_table.as_ref().unwrap();
    assert_eq!(table.targets.len(), 1);
    assert_eq!(table.targets[0].deltas.len(), 1);
    let idx = table.targets[0].deltas[0].point_index as usize;
    let SourceMap::Surface { parts } = &decoded.locations else {
        panic!()
    };
    let addr = &parts["axle"].points[idx];
    assert_eq!(parts["axle"].point_id(addr), Some("dot"));
}

#[test]
fn morph_index_preserves_patch_names_generated_uvs_and_missing_addresses() {
    use voxlet_compiler::pipelines::surface::MorphTargetSpec;
    let mut doc = spindle();
    let Representation::Surface(model) = doc.representations.get_mut("solid").unwrap() else {
        panic!()
    };
    let node = model.nodes.get_mut("axle").unwrap();
    node.patches
        .insert("other".into(), node.patches["mark"].clone());
    let built = doc.encode("solid").unwrap().decode().unwrap();
    let SourceMap::Surface { parts } = &built.locations else {
        panic!()
    };
    let map = &parts["axle"];
    let asset = built
        .bundle
        .surfels
        .iter()
        .find(|s| s.id.ends_with(".axle"))
        .unwrap();
    let find = |name: &str| {
        map.points
            .iter()
            .position(|a| map.patches[a.patch as usize] == name)
            .unwrap()
    };
    let generated = &map.points[find("cylinder")];
    let mut spec: MorphTargetSpec = serde_json::from_value(json!({
        "base_geometry_revision":"r","part":"axle","deltas":[
            {"address":{"kind":"named","patch":"other","point_id":"dot"},"pos_delta":[0,1,0]},
            {"address":{"kind":"generated","patch":"cylinder","section":generated.section,
              "uv":generated.uv},"pos_delta":[1,0,0]}
        ],
        "critical_points":[{"kind":"named","patch":"mark","point_id":"dot"}]
    }))
    .unwrap();
    let (target, _) = spec.compile_for_part("bend", map, asset).unwrap();
    let mut expected = [find("other"), find("cylinder")];
    expected.sort();
    assert_eq!(
        target
            .deltas
            .iter()
            .map(|d| d.point_index as usize)
            .collect::<Vec<_>>(),
        expected
    );
    let mut erased = map.clone();
    erased.points.remove(find("mark"));
    assert!(spec.compile_for_part("bend", &erased, asset).is_err());
    spec.critical_points.clear();
    assert!(spec.compile_for_part("bend", &erased, asset).is_ok());
}
