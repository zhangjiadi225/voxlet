use super::{cmd, flag_with_identity, json, Index, Policy, ScratchDir};
use serde_json::Value;
use std::path::{Path, PathBuf};
use voxlet_authoring::{
    identity::NamedTarget,
    repository::WorldEdit,
    scene::{Cast, Scene},
};

struct Fixture {
    tmp: ScratchDir,
    parent: PathBuf,
    base: String,
    table: Value,
    identity_id: String,
    parent_before: Value,
}

fn edit(lib: &Path, request: &Value) -> Result<Value, String> {
    serde_json::from_value::<WorldEdit>(request.clone())
        .unwrap()
        .apply(lib)
}

fn history(lib: &Path) -> Value {
    Scene::world_history(&lib.join("take")).unwrap()
}

fn accept(draft: &Value) -> Value {
    json!({
        "mode": "world_accept",
        "scene": "take",
        "base_revision": draft["base_revision"],
        "candidate_revision": draft["candidate_revision"]
    })
}

fn paint_trial(
    base_revision: &Value,
    operation_id: &str,
    scope: &str,
    base_generation: usize,
    identity_id: &str,
    rgb: [u8; 3],
) -> Value {
    json!({
        "mode": "world_identity_trial",
        "scene": "take",
        "base_revision": base_revision,
        "operation_id": operation_id,
        "identity_edit": {
            "actor": "left",
            "scope": scope,
            "base_generation": base_generation,
            "identity_id": identity_id,
            "target": {"name": "mark", "group": "edge"},
            "edit": {"kind": "paint", "rgb": rgb}
        }
    })
}

fn setup() -> Fixture {
    let tmp = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let lib = tmp.path();
    let (doc, table) = flag_with_identity();
    let base = doc.revision().unwrap();
    let parent = lib.join("flag");
    Index::create(&parent, &doc, Policy::default()).unwrap();
    Index::apply(
        &parent,
        &cmd(
            &base,
            "bind",
            json!({"mode": "save_identity", "base_generation": 1, "name": "mark", "table": &table}),
        ),
    )
    .unwrap();
    let parent_before = Index::identity_bindings(&parent, None).unwrap();
    assert_eq!(parent_before["generation"], 2);
    let identity_id = parent_before["identity_id"].as_str().unwrap().to_owned();
    let cast: Cast = serde_json::from_value(json!({
        "id": "take",
        "assets": {"flag": {"directory": "flag", "rep": "small"}},
        "actors": {
            "left": {"asset": "flag", "action": "wind", "position": [0, 0, 0]},
            "right": {"asset": "flag", "action": "wind", "position": [8, 0, 0]}
        }
    }))
    .unwrap();
    cast.resolve(lib).unwrap().save(&lib.join("take")).unwrap();
    Fixture {
        tmp,
        parent,
        base,
        table,
        identity_id,
        parent_before,
    }
}

fn assert_migrated_branch(fork: &Path, expected_rev: &str, table: &Value, expected_rgb: [u8; 3]) {
    let migrated = Index::identity_bindings(fork, None).unwrap();
    assert_eq!(migrated["revision"], expected_rev);
    assert_eq!(
        migrated["bindings"]["tables"]["mark"]["revision"],
        expected_rev
    );
    assert_eq!(
        migrated["bindings"]["tables"]["mark"]["links"],
        table["links"]
    );
    assert_eq!(migrated["bindings"]["pending"], json!({}));
    let target = NamedTarget {
        name: "mark".into(),
        group: "edge".into(),
    };
    let catalog = Index::identity_catalog(fork, Some(&target)).unwrap();
    assert_eq!(catalog["appearance"]["pixel_rgb"], json!(expected_rgb));
    assert_eq!(catalog["appearance"]["surface_rgb"], json!(expected_rgb));
}

#[test]
fn actor_and_asset_scope_identity_trials_migrate_and_restore() {
    let f = setup();
    let lib = f.tmp.path();
    let initial = history(lib);

    // Wrong identity_id or stale base_generation must be rejected without mutating the scene.
    let bad_id = paint_trial(
        &initial["base_revision"],
        "bad-id",
        "actor",
        2,
        "0000000000000000",
        [20, 120, 220],
    );
    assert!(edit(lib, &bad_id).is_err());
    let bad_gen = paint_trial(
        &initial["base_revision"],
        "bad-gen",
        "actor",
        1,
        &f.identity_id,
        [20, 120, 220],
    );
    assert!(edit(lib, &bad_gen).is_err());
    assert_eq!(history(lib), initial);

    // Actor scope splits only the selected actor onto a new alias.
    let actor_trial = paint_trial(
        &initial["base_revision"],
        "paint-left",
        "actor",
        2,
        &f.identity_id,
        [20, 120, 220],
    );
    let draft = edit(lib, &actor_trial).unwrap();
    assert_eq!(draft["scope"], "actor");
    assert_eq!(draft["actor"], "left");
    let new_alias = draft["asset"].as_str().unwrap().to_owned();
    assert_ne!(new_alias, "flag");
    assert_eq!(
        draft["identity_summary"]["target"],
        json!({"name": "mark", "group": "edge"})
    );
    assert!(draft["asset_trials"].get(new_alias.as_str()).is_some());
    assert!(draft["asset_trials"].get("flag").is_none());

    // Identical retry succeeds with the same draft; altered input under the same operation_id fails.
    assert_eq!(edit(lib, &actor_trial).unwrap(), draft);
    let altered = paint_trial(
        &initial["base_revision"],
        "paint-left",
        "actor",
        2,
        &f.identity_id,
        [10, 10, 10],
    );
    assert!(edit(lib, &altered).unwrap_err().contains("reused"));
    assert_eq!(
        Index::identity_bindings(&f.parent, None).unwrap(),
        f.parent_before
    );

    let published = edit(lib, &accept(&draft)).unwrap();
    assert_eq!(published["scene_id"], draft["candidate_revision"]);
    assert_eq!(published["cast"]["actors"]["left"]["asset"], new_alias);
    assert_eq!(published["cast"]["actors"]["right"]["asset"], "flag");
    assert_eq!(published["cast"]["assets"]["flag"]["directory"], "flag");
    assert_eq!(published["cast"]["assets"]["flag"]["revision"], f.base);

    let actor_rev = draft["asset_trials"][&new_alias]["revision"]
        .as_str()
        .unwrap();
    assert_ne!(actor_rev, f.base);
    assert_eq!(
        published["cast"]["assets"][&new_alias]["revision"],
        actor_rev
    );
    let actor_fork = lib.join(
        published["cast"]["assets"][&new_alias]["directory"]
            .as_str()
            .unwrap(),
    );
    assert_migrated_branch(&actor_fork, actor_rev, &f.table, [20, 120, 220]);
    assert_eq!(
        Index::identity_bindings(&f.parent, None).unwrap(),
        f.parent_before
    );

    // Restoring the initial scene returns both actors to the original shared alias.
    let restored = edit(
        lib,
        &json!({
            "mode": "world_restore",
            "scene": "take",
            "base_revision": published["base_revision"],
            "revision": initial["scene_id"]
        }),
    )
    .unwrap();
    assert_eq!(restored["cast"], initial["cast"]);
    assert_ne!(restored["base_revision"], initial["base_revision"]);

    // Explicit asset scope updates the shared alias so both actors advance together.
    let asset_trial = paint_trial(
        &restored["base_revision"],
        "paint-shared",
        "asset",
        2,
        &f.identity_id,
        [220, 80, 40],
    );
    let shared_draft = edit(lib, &asset_trial).unwrap();
    assert_eq!(shared_draft["scope"], "asset");
    assert_eq!(shared_draft["actor"], "left");
    assert_eq!(shared_draft["asset"], "flag");
    assert!(shared_draft["asset_trials"].get("flag").is_some());

    let shared = edit(lib, &accept(&shared_draft)).unwrap();
    assert_eq!(shared["cast"]["actors"]["left"]["asset"], "flag");
    assert_eq!(shared["cast"]["actors"]["right"]["asset"], "flag");
    assert_eq!(shared["cast"]["assets"].as_object().unwrap().len(), 1);
    let shared_rev = shared_draft["asset_trials"]["flag"]["revision"]
        .as_str()
        .unwrap();
    assert_ne!(shared_rev, f.base);
    assert_eq!(shared["cast"]["assets"]["flag"]["revision"], shared_rev);
    let shared_fork = lib.join(
        shared["cast"]["assets"]["flag"]["directory"]
            .as_str()
            .unwrap(),
    );
    assert_migrated_branch(&shared_fork, shared_rev, &f.table, [220, 80, 40]);
    assert_eq!(
        Index::identity_bindings(&f.parent, None).unwrap(),
        f.parent_before
    );
}

#[test]
fn discard_and_post_draft_source_binding_block_world_accept() {
    let f = setup();
    let lib = f.tmp.path();
    let initial = history(lib);

    // Discarding a staged identity draft clears it and prevents later acceptance.
    let trial = paint_trial(
        &initial["base_revision"],
        "discard-me",
        "actor",
        2,
        &f.identity_id,
        [20, 120, 220],
    );
    let draft = edit(lib, &trial).unwrap();
    let mut discard = accept(&draft);
    discard["mode"] = json!("world_discard");
    edit(lib, &discard).unwrap();
    assert_eq!(history(lib), initial);
    assert!(edit(lib, &accept(&draft)).is_err());

    // Advancing the source project's bindings after drafting must invalidate world_accept
    // even when the source document bytes and revision stay identical.
    let fresh = paint_trial(
        &initial["base_revision"],
        "stale-accept",
        "actor",
        2,
        &f.identity_id,
        [20, 120, 220],
    );
    let staged = edit(lib, &fresh).unwrap();
    let before_accept = history(lib);
    Index::apply(
        &f.parent,
        &cmd(
            &f.base,
            "bind-extra",
            json!({"mode": "save_identity", "base_generation": 2, "name": "extra", "table": &f.table}),
        ),
    )
    .unwrap();
    let updated = Index::identity_bindings(&f.parent, None).unwrap();
    assert_eq!(updated["generation"], 3);
    assert_eq!(updated["revision"], f.base);

    assert!(edit(lib, &accept(&staged)).is_err());
    assert_eq!(history(lib), before_accept);
}

#[test]
fn second_actor_scope_paint_edits_unshared_fork_without_new_alias() {
    let f = setup();
    let lib = f.tmp.path();
    let initial = history(lib);

    // First actor-scoped paint splits the shared alias for `left` onto a dedicated fork.
    let first_trial = paint_trial(
        &initial["base_revision"],
        "paint-left-first",
        "actor",
        2,
        &f.identity_id,
        [20, 120, 220],
    );
    let first_draft = edit(lib, &first_trial).unwrap();
    let alias = first_draft["asset"].as_str().unwrap().to_owned();
    assert_ne!(alias, "flag");
    let first_published = edit(lib, &accept(&first_draft)).unwrap();
    let first_rev = first_published["cast"]["assets"][&alias]["revision"]
        .as_str()
        .unwrap()
        .to_owned();
    let first_fork = lib.join(
        first_published["cast"]["assets"][&alias]["directory"]
            .as_str()
            .unwrap(),
    );
    let fork_bindings = Index::identity_bindings(&first_fork, None).unwrap();
    let fork_gen = usize::try_from(fork_bindings["generation"].as_u64().unwrap()).unwrap();
    let fork_identity_id = fork_bindings["identity_id"].as_str().unwrap().to_owned();
    assert_eq!(fork_gen, 1);
    assert_ne!(fork_identity_id, f.identity_id);

    // Stale parent generation or identity_id must be rejected against the forked alias.
    let stale_gen = paint_trial(
        &first_published["base_revision"],
        "stale-fork-gen",
        "actor",
        2,
        &fork_identity_id,
        [240, 160, 40],
    );
    assert!(edit(lib, &stale_gen).is_err());
    let stale_id = paint_trial(
        &first_published["base_revision"],
        "stale-fork-id",
        "actor",
        fork_gen,
        &f.identity_id,
        [240, 160, 40],
    );
    assert!(edit(lib, &stale_id).is_err());
    assert_eq!(history(lib), first_published);

    // Second actor-scoped paint targets the now-unshared alias directly without cloning a new one.
    let second_trial = paint_trial(
        &first_published["base_revision"],
        "paint-left-second",
        "actor",
        fork_gen,
        &fork_identity_id,
        [240, 160, 40],
    );
    let second_draft = edit(lib, &second_trial).unwrap();
    assert_eq!(second_draft["scope"], "actor");
    assert_eq!(second_draft["actor"], "left");
    assert_eq!(second_draft["asset"], alias);
    assert_eq!(second_draft["asset_trials"].as_object().unwrap().len(), 1);
    assert!(second_draft["asset_trials"].get(alias.as_str()).is_some());

    let second_published = edit(lib, &accept(&second_draft)).unwrap();
    assert_eq!(
        second_published["scene_id"],
        second_draft["candidate_revision"]
    );
    assert_eq!(second_published["cast"]["actors"]["left"]["asset"], alias);
    assert_eq!(second_published["cast"]["actors"]["right"]["asset"], "flag");
    assert_eq!(
        second_published["cast"]["assets"]
            .as_object()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(
        second_published["cast"]["assets"]["flag"],
        first_published["cast"]["assets"]["flag"]
    );
    let second_rev = second_draft["asset_trials"][&alias]["revision"]
        .as_str()
        .unwrap();
    assert_ne!(second_rev, first_rev.as_str());
    assert_ne!(second_rev, f.base.as_str());
    assert_eq!(
        second_published["cast"]["assets"][&alias]["revision"],
        second_rev
    );
    let second_fork = lib.join(
        second_published["cast"]["assets"][&alias]["directory"]
            .as_str()
            .unwrap(),
    );
    assert_migrated_branch(&second_fork, second_rev, &f.table, [240, 160, 40]);
    assert_eq!(
        Index::identity_bindings(&first_fork, None).unwrap(),
        fork_bindings
    );
    assert_eq!(
        Index::identity_bindings(&f.parent, None).unwrap(),
        f.parent_before
    );
}
