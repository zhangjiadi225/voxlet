use std::path::PathBuf;

use voxlet_compiler::{
    compile_recipe_with_packs, compile_scene_file, load_asset_pack, validate_asset_pack,
    validate_world_bundle, SceneRecipeSpec,
};
use voxlet_format::{VoxletAssetPack, VoxletLimits, VoxletWorldBundle};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf()
}

#[test]
fn official_song_bianjing_asset_pack_and_showcase_scenes_compile_and_roundtrip() {
    let root = repo_root();
    let limits = VoxletLimits::default();

    // 1. Validate standalone `song-bianjing` Asset Pack (`pack.json` -> `.vxpack` roundtrip)
    let pack_path = root.join("examples/packs/song-bianjing/pack.json");
    let pack = load_asset_pack(&pack_path, &limits).expect("load song-bianjing pack.json");
    let pack_report = validate_asset_pack(&pack, &limits);
    assert!(
        pack_report.is_valid(),
        "Asset pack validation errors: {:?}",
        pack_report.errors
    );
    assert_eq!(pack.bricks.len(), 11);
    assert_eq!(pack.cards.len(), 2);
    assert_eq!(pack.rigs.len(), 3);

    let vxpack_bytes = pack.encode_vxpack().expect("encode .vxpack");
    let decoded_pack =
        VoxletAssetPack::decode_vxpack(&vxpack_bytes, &limits).expect("decode .vxpack");
    assert_eq!(decoded_pack.bricks.len(), pack.bricks.len());
    assert_eq!(decoded_pack.rigs.len(), pack.rigs.len());

    // 2. Validate flagship `qingming-rainbow-bridge/scene.json`
    let qingming_path = root.join("examples/scenes/qingming-rainbow-bridge/scene.json");
    let qingming = compile_scene_file(&qingming_path, &limits).expect("compile qingming scene");
    let qm_report = validate_world_bundle(&qingming, &limits);
    assert!(
        qm_report.is_valid(),
        "Qingming scene validation errors: {:?}",
        qm_report.errors
    );
    assert_eq!(qingming.chunks.len(), 76);
    assert_eq!(qingming.placed_cards.len(), 56);
    assert_eq!(qingming.actors.len(), 68);
    assert_eq!(qingming.director_cues.len(), 1);

    // Verify compiling against binary `.vxpack` produces the exact same scene bundle
    let raw_recipe: SceneRecipeSpec =
        serde_json::from_slice(&std::fs::read(&qingming_path).unwrap()).unwrap();
    let from_binary_pack = compile_recipe_with_packs(&raw_recipe, &[decoded_pack]);
    assert_eq!(from_binary_pack.chunks.len(), qingming.chunks.len());
    assert_eq!(from_binary_pack.bricks.len(), qingming.bricks.len());
    assert_eq!(from_binary_pack.actors.len(), qingming.actors.len());

    let vxc_bytes = qingming.encode_vxc().expect("encode qingming .vxc");
    assert!(vxc_bytes.len() < 120 * 1024);
    let decoded_vxc = VoxletWorldBundle::decode_vxc(&vxc_bytes, &limits).expect("decode .vxc");
    assert_eq!(decoded_vxc.actors.len(), 68);

    // 3. Validate second showcase scene `waterside-tavern/scene.json` reusing the same Asset Pack
    let tavern_path = root.join("examples/scenes/waterside-tavern/scene.json");
    let tavern = compile_scene_file(&tavern_path, &limits).expect("compile waterside-tavern scene");
    let tavern_report = validate_world_bundle(&tavern, &limits);
    assert!(
        tavern_report.is_valid(),
        "Waterside tavern validation errors: {:?}",
        tavern_report.errors
    );
    assert_eq!(tavern.actors.len(), 4);

    // 4. Validate `iconic-avatars` Asset Pack & all 5 official Avatar / All-Star showcase scenes
    let avatar_pack_path = root.join("examples/packs/iconic-avatars/pack.json");
    let avatar_pack =
        load_asset_pack(&avatar_pack_path, &limits).expect("load iconic-avatars pack.json");
    let avatar_pack_report = validate_asset_pack(&avatar_pack, &limits);
    assert!(
        avatar_pack_report.is_valid(),
        "Iconic avatars pack validation errors: {:?}",
        avatar_pack_report.errors
    );
    assert_eq!(avatar_pack.rigs.len(), 4);

    for scene_slug in [
        "avatar-trump",
        "avatar-idol-hooper",
        "avatar-wukong",
        "avatar-jensen",
        "iconic-allstars-stage",
    ] {
        let sp = root
            .join("examples/scenes")
            .join(scene_slug)
            .join("scene.json");
        let compiled = compile_scene_file(&sp, &limits).expect("compile avatar scene");
        let rep = validate_world_bundle(&compiled, &limits);
        assert!(
            rep.is_valid(),
            "Scene '{scene_slug}' validation errors: {:?}",
            rep.errors
        );
    }
}
