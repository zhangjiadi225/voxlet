use std::path::PathBuf;

use image::{Rgba, RgbaImage};
use voxlet_compiler::{
    bake_mesh_to_sparse_brick, compile_recipe_with_packs, compile_scene_file,
    dissect_layers_to_pack, dissect_spritesheet_to_pack, load_asset_pack, load_glb_bytes,
    parse_clip_specs, validate_asset_pack, validate_world_bundle, DissectSpriteOptions, LayerSpec,
    SceneRecipeSpec,
};
use voxlet_format::{
    decode_octahedral_normal, encode_octahedral_normal, VoxletAssetPack, VoxletLimits,
    VoxletWorldBundle,
};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf()
}

fn build_synthetic_textured_sphere_glb() -> Vec<u8> {
    let lat_segs = 14usize;
    let lon_segs = 20usize;
    let mut positions = Vec::<[f32; 3]>::new();
    let mut normals = Vec::<[f32; 3]>::new();
    let mut uvs = Vec::<[f32; 2]>::new();
    let mut indices = Vec::<u16>::new();

    for i in 0..=lat_segs {
        let v = i as f32 / lat_segs as f32;
        let theta = v * std::f32::consts::PI;
        for j in 0..=lon_segs {
            let u = j as f32 / lon_segs as f32;
            let phi = u * std::f32::consts::TAU;
            let nx = theta.sin() * phi.cos();
            let ny = theta.cos();
            let nz = theta.sin() * phi.sin();
            positions.push([nx, ny, nz]);
            normals.push([nx, ny, nz]);
            uvs.push([u, v]);
        }
    }
    for i in 0..lat_segs {
        for j in 0..lon_segs {
            let a = (i * (lon_segs + 1) + j) as u16;
            let b = a + 1;
            let c = a + (lon_segs + 1) as u16;
            let d = c + 1;
            indices.extend_from_slice(&[a, c, b, b, c, d]);
        }
    }

    let mut bin = Vec::<u8>::new();
    let pos_off = bin.len();
    for p in &positions {
        for f in p {
            bin.extend_from_slice(&f.to_le_bytes());
        }
    }
    let pos_len = bin.len() - pos_off;

    let norm_off = bin.len();
    for n in &normals {
        for f in n {
            bin.extend_from_slice(&f.to_le_bytes());
        }
    }
    let norm_len = bin.len() - norm_off;

    let uv_off = bin.len();
    for t in &uvs {
        for f in t {
            bin.extend_from_slice(&f.to_le_bytes());
        }
    }
    let uv_len = bin.len() - uv_off;

    let idx_off = bin.len();
    for k in &indices {
        bin.extend_from_slice(&k.to_le_bytes());
    }
    let idx_len = bin.len() - idx_off;
    while !bin.len().is_multiple_of(4) {
        bin.push(0);
    }

    let gltf_json = serde_json::json!({
        "asset": { "version": "2.0" },
        "buffers": [{ "byteLength": bin.len() }],
        "bufferViews": [
            { "buffer": 0, "byteOffset": pos_off, "byteLength": pos_len },
            { "buffer": 0, "byteOffset": norm_off, "byteLength": norm_len },
            { "buffer": 0, "byteOffset": uv_off, "byteLength": uv_len },
            { "buffer": 0, "byteOffset": idx_off, "byteLength": idx_len }
        ],
        "accessors": [
            { "bufferView": 0, "componentType": 5126, "count": positions.len(), "type": "VEC3" },
            { "bufferView": 1, "componentType": 5126, "count": normals.len(), "type": "VEC3" },
            { "bufferView": 2, "componentType": 5126, "count": uvs.len(), "type": "VEC2" },
            { "bufferView": 3, "componentType": 5123, "count": indices.len(), "type": "SCALAR" }
        ],
        "materials": [{
            "pbrMetallicRoughness": {
                "baseColorFactor": [0.30, 0.56, 0.96, 1.0]
            }
        }],
        "meshes": [{
            "primitives": [{
                "attributes": { "POSITION": 0, "NORMAL": 1, "TEXCOORD_0": 2 },
                "indices": 3,
                "material": 0
            }]
        }]
    });
    let mut json_bytes = serde_json::to_vec(&gltf_json).unwrap();
    while !json_bytes.len().is_multiple_of(4) {
        json_bytes.push(b' ');
    }

    let total_len = 12 + 8 + json_bytes.len() + 8 + bin.len();
    let mut out = Vec::with_capacity(total_len);
    out.extend_from_slice(b"glTF");
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&(total_len as u32).to_le_bytes());
    out.extend_from_slice(&(json_bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(&0x4E4F534Au32.to_le_bytes());
    out.extend_from_slice(&json_bytes);
    out.extend_from_slice(&(bin.len() as u32).to_le_bytes());
    out.extend_from_slice(&0x004E4942u32.to_le_bytes());
    out.extend_from_slice(&bin);
    out
}

#[test]
fn official_song_bianjing_asset_pack_and_showcase_scenes_compile_and_roundtrip() {
    let root = repo_root();
    let limits = VoxletLimits::default();

    // 1. Validate standalone `song-bianjing` Asset Pack (`pack.json` -> `.vxpack` v2 roundtrip)
    let pack_path = root.join("showcase/packs/song-bianjing/pack.json");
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
    let qingming_path = root.join("showcase/scenes/qingming-rainbow-bridge/scene.json");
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
    let tavern_path = root.join("showcase/scenes/waterside-tavern/scene.json");
    let tavern = compile_scene_file(&tavern_path, &limits).expect("compile waterside-tavern scene");
    let tavern_report = validate_world_bundle(&tavern, &limits);
    assert!(
        tavern_report.is_valid(),
        "Waterside tavern validation errors: {:?}",
        tavern_report.errors
    );
    assert_eq!(tavern.actors.len(), 4);

    // 4. Validate `deepseek-whale` true-color RGBA8 sprite pack & stage scene if present
    let ds_pack_path = root.join("showcase/packs/deepseek-whale/pack.json");
    if ds_pack_path.exists() {
        let ds_pack = load_asset_pack(&ds_pack_path, &limits).expect("load deepseek-whale pack");
        let ds_rep = validate_asset_pack(&ds_pack, &limits);
        assert!(ds_rep.is_valid(), "deepseek-whale errors: {:?}", ds_rep.errors);
        assert!(ds_pack.cards[0].is_true_color());
        assert_eq!(ds_pack.cards[0].frame_count(), 128);
        assert_eq!(ds_pack.rigs[0].clips.len(), 4);

        let ds_scene_path = root.join("showcase/scenes/deepseek-whale-stage/scene.json");
        let ds_scene = compile_scene_file(&ds_scene_path, &limits).expect("compile ds stage");
        let ds_scene_rep = validate_world_bundle(&ds_scene, &limits);
        assert!(
            ds_scene_rep.is_valid(),
            "deepseek-whale-stage errors: {:?}",
            ds_scene_rep.errors
        );
    }
}

#[test]
fn dissector_2d_2_5d_and_sparse_surface_glb_baker_work_cleanly() {
    let limits = VoxletLimits::default();
    let tmp = std::env::temp_dir().join("voxlet-dissect-bake-test");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();

    // 1. Test octahedral normal encoding roundtrip accuracy
    for n in [
        [0.0f32, 0.0, 1.0],
        [0.0, 0.0, -1.0],
        [0.577, 0.577, 0.577],
        [-0.707, 0.0, -0.707],
        [0.2, -0.9, 0.387],
    ] {
        let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        let unit = [n[0] / len, n[1] / len, n[2] / len];
        let dec = decode_octahedral_normal(encode_octahedral_normal(unit));
        let dot = unit[0] * dec[0] + unit[1] * dec[1] + unit[2] * dec[2];
        assert!(dot > 0.99, "normal roundtrip dot {dot} too low for {unit:?}");
    }

    // 2. Test 2D spritesheet flood-fill keying, baseline alignment, and rig generation
    let mut sheet = RgbaImage::from_pixel(64, 32, Rgba([0, 255, 0, 255]));
    for frame_i in 0..2u32 {
        let ox = frame_i * 32;
        for y in 8..28 {
            for x in (ox + 10)..(ox + 22) {
                sheet.put_pixel(x, y, Rgba([60, 120, 240, 255]));
            }
        }
        // White highlight inside sprite must survive background removal!
        sheet.put_pixel(ox + 15, 14, Rgba([255, 255, 255, 255]));
    }
    let sheet_path = tmp.join("sheet.png");
    sheet.save(&sheet_path).unwrap();

    let pack_dir = tmp.join("packs/test-sprite");
    let scene_dir = tmp.join("scenes/test-sprite");
    let rep = dissect_spritesheet_to_pack(
        &sheet_path,
        &pack_dir,
        Some(&scene_dir),
        &DissectSpriteOptions {
            id: "mini".into(),
            grid: Some((2, 1)),
            auto_slice: false,
            target_height: 24,
            clips: parse_clip_specs("idle:0-1").unwrap(),
            fps: 6.0,
            bg_tolerance: 38.0,
            world_height_voxels: 16.0,
            ..DissectSpriteOptions::default()
        },
    )
    .unwrap();
    assert_eq!(rep.frame_count, 2);
    assert_eq!(rep.detected_bg_rgb, Some([0, 255, 0]));
    let loaded = load_asset_pack(&pack_dir.join("pack.json"), &limits).unwrap();
    assert!(validate_asset_pack(&loaded, &limits).is_valid());
    assert!(loaded.cards[0].is_true_color());

    // 3. Test 2.5D layered dissector
    let lpack = tmp.join("packs/test-layers");
    let lscene = tmp.join("scenes/test-layers");
    dissect_layers_to_pack(
        "parallax",
        &[
            LayerSpec {
                name: "back".into(),
                image_path: sheet_path.display().to_string(),
                y_depth: 10.0,
                z_base: 0.0,
                height_voxels: 24.0,
                roll_sway_rad: 0.05,
            },
            LayerSpec {
                name: "front".into(),
                image_path: sheet_path.display().to_string(),
                y_depth: 0.0,
                z_base: 0.0,
                height_voxels: 20.0,
                roll_sway_rad: 0.08,
            },
        ],
        &lpack,
        &lscene,
        38.0,
    )
    .unwrap();
    let l_bundle = compile_scene_file(&lscene.join("scene.json"), &limits).unwrap();
    assert!(validate_world_bundle(&l_bundle, &limits).is_valid());
    assert_eq!(l_bundle.actors.len(), 1);
    assert_eq!(l_bundle.actors[0].id, "hero_layered");
    assert_eq!(l_bundle.rigs[0].bones.len(), 3);

    // 4. Test GLB binary parsing + sparse 8^3 surface shell baking
    let glb = build_synthetic_textured_sphere_glb();
    let mesh = load_glb_bytes(&glb, "sphere.glb").unwrap();
    let (brick, bake_rep) = bake_mesh_to_sparse_brick(&mesh, "sphere_surface", 64);
    assert!(bake_rep.active_voxels > 1000);
    assert!(
        bake_rep.occupancy_ratio < 0.72,
        "hollow surface shell expected empty interior macro cells, got {}",
        bake_rep.occupancy_ratio
    );
    let sparse = brick.frames[0].sparse_surface.as_ref().unwrap();
    assert_eq!(sparse.active_voxel_count(), bake_rep.active_voxels);

    let _ = std::fs::remove_dir_all(&tmp);
}
