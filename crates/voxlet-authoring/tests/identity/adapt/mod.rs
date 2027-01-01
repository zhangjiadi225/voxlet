//! Shared fixture helpers for phase-7 adaptive surface identity tests.

pub(super) use crate::{
    named::{accept, bindings, groups_table, open, paint_trial, save, send},
    point,
};
pub(super) use serde_json::{json, Value};
pub(super) use voxlet_authoring::portable::Session;
pub(super) use voxlet_compiler::entity::Document;
use voxlet_compiler::pipelines::sprite::parts::PngTile;

type GroupSpec<'a> = (&'a str, &'a [[u16; 2]], &'a [&'a str]);

fn raw(points: Value) -> Value {
    let mut raw = json!(super::live_doc());
    raw["parts"]["face"]["locked"] = json!([]);
    let mut rgba = Vec::with_capacity(9 * 3 * 4);
    for y in 0..3u8 {
        for x in 0..9u8 {
            rgba.extend_from_slice(&[20 + x * 20, 40 + y * 30, 80 + (x + y) * 10, 255]);
        }
    }
    let tile = PngTile::from_rgba(9, 3, &rgba, [0, 0]).unwrap();
    let front = &mut raw["representations"]["front"];
    front["canvas"] = json!([9, 8]);
    front["live"]["tiles"] = json!({"start": tile});
    front["live"]["layers"][0]["pivot"] = json!([0, 0]);
    front["live"]["layers"][0]["sampling"] = json!("nearest");
    let patch = &mut raw["representations"]["solid"]["nodes"]["face"]["patches"]["ink"];
    patch["shape"]["points"] = points;
    patch["strokes"] = json!([]);
    raw
}

fn pt(x: f32, z: f32, r: f32) -> Value {
    json!({"pos": [x, 0.0, z], "normal": [0.0, -1.0, 0.0], "radius": r})
}

fn adapt(rev: &Value, id: &Value, surface: Value) -> Value {
    json!({
        "op": "identity_trial",
        "base_revision": rev,
        "identity_id": id,
        "target": {"name": "rest", "group": "core"},
        "edit": {"kind": "adapt", "surface": surface},
    })
}

fn migration(session: &mut Session, t: &Value, trial: &Value) -> Value {
    send(
        session,
        json!({
            "op": "identity_draft",
            "scope": {"kind": "bindings", "table": t},
            "base_revision": &t["revision"],
            "candidate_revision": &trial["candidate_revision"],
        }),
    )
    .unwrap()["evidence"]["identity_migration"]
        .take()
}

fn points(session: &mut Session, rev: &Value) -> Value {
    let rev_str = rev.as_str().unwrap();
    let out = session
        .execute(serde_json::from_value(json!({"op": "export", "revision": rev_str})).unwrap())
        .unwrap();
    let raw: Value =
        serde_json::from_slice(&out.files[&format!("sources/{rev_str}.json")]).unwrap();
    raw["representations"]["solid"]["nodes"]["face"]["patches"]["ink"]["shape"]["points"].clone()
}

mod collapse;
mod coordinated;
#[cfg(not(target_arch = "wasm32"))]
mod coordinated_history;
mod density;
mod guards;
#[cfg(not(target_arch = "wasm32"))]
mod history;
mod raw_ops;
mod repair;
mod structural;
