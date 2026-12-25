//! Environment-independent on-device compiler dispatcher for native hosts (iOS, Android, desktop).
//!
//! Pure Rust with zero subprocesses, zero Python/CUDA/ffmpeg assumptions, and zero `/tmp`
//! assumptions (temporary staging dirs are created alongside `out_vxc_path` inside the host
//! app's own writable sandbox and removed automatically via RAII).

#[cfg(feature = "native-compiler")]
mod impl_enabled {
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU64, Ordering};

    use image::codecs::png::PngEncoder;
    use image::{ExtendedColorType, ImageEncoder};
    use serde::Deserialize;
    use serde_json::{json, Value};
    use voxlet_compiler::{
        bake_mesh_assets, compile_scene_file,
        convert_glb_bytes_to_vxc_with_representation, convert_image_bytes_to_vxc,
        craft_pixel_grid_to_vxc, dissect_spritesheet_to_pack, parse_clip_specs,
        validate_world_bundle, validate_world_spatial, BakeAnimOptions, DissectSpriteOptions,
        ImageConvertOptions, MeshRepresentation, PixelDownscaleMode, PixelGridRecipe,
        PixelizeConfig,
    };
    use voxlet_format::{
        ActorBehavior, IndexedDeltaAccessor, PixelCardAsset, SceneActorSpec, VoxletLimits,
        VoxletWorldBundle,
    };

    static TMP_COUNTER: AtomicU64 = AtomicU64::new(1);

    struct ScopedTempDir(PathBuf);

    impl ScopedTempDir {
        fn create_next_to(target_file: &Path, tag: &str) -> Result<Self, String> {
            let base = target_file
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or_else(|| Path::new("."));
            fs::create_dir_all(base).map_err(|e| {
                format!(
                    "failed creating writable output directory '{}': {e}",
                    base.display()
                )
            })?;
            let seq = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
            let dir = base.join(format!(".voxlet_tmp_{tag}_{}_{}", std::process::id(), seq));
            fs::create_dir_all(&dir).map_err(|e| {
                format!("failed creating staging directory '{}': {e}", dir.display())
            })?;
            Ok(Self(dir))
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for ScopedTempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[derive(Deserialize)]
    #[serde(tag = "op", rename_all = "snake_case")]
    enum CompilerRequest {
        CraftPixel {
            recipe: PixelGridRecipe,
            out_vxc_path: String,
            #[serde(default)]
            poster_png_path: Option<String>,
            #[serde(default)]
            poster_size: Option<u32>,
        },
        ConvertImage {
            input_path: String,
            out_vxc_path: String,
            #[serde(default)]
            poster_png_path: Option<String>,
            #[serde(default)]
            poster_size: Option<u32>,
            #[serde(default)]
            id: Option<String>,
            #[serde(default)]
            target_height: Option<u32>,
            #[serde(default)]
            mode: Option<String>,
            #[serde(default)]
            palette_colors: Option<u16>,
            #[serde(default)]
            outline_expand: Option<f32>,
            #[serde(default)]
            dither_strength: Option<f32>,
            #[serde(default)]
            bg_tolerance: Option<f32>,
            #[serde(default)]
            grid: Option<String>,
            #[serde(default)]
            auto_slice: Option<bool>,
            #[serde(default)]
            clips: Option<String>,
            #[serde(default)]
            fps: Option<f32>,
        },
        ConvertMesh {
            input_path: String,
            out_vxc_path: String,
            #[serde(default)]
            id: Option<String>,
            #[serde(default)]
            resolution: Option<u16>,
            #[serde(default)]
            representation: Option<String>,
            #[serde(default)]
            surfel_outline: Option<bool>,
            #[serde(default)]
            retarget_presets: Option<bool>,
            #[serde(default)]
            attach_modular_sockets: Option<bool>,
        },
        InspectBundle {
            vxc_path: String,
        },
        ValidateBundle {
            vxc_path: String,
            #[serde(default)]
            strict_spatial: Option<bool>,
        },
    }

    fn ensure_parent_dir(path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent).map_err(|e| {
                    format!("failed creating directory '{}': {e}", parent.display())
                })?;
            }
        }
        Ok(())
    }

    fn decode_card_frame0_rgba(
        bundle: &VoxletWorldBundle,
        card: &PixelCardAsset,
    ) -> Option<(u32, u32, Vec<u8>)> {
        let w = card.width as u32;
        let h = card.height as u32;
        if w == 0 || h == 0 {
            return None;
        }
        if card.is_indexed_palette() {
            let mut acc = IndexedDeltaAccessor::new(card)?;
            let mut frames = acc.frames(card);
            let rgba = frames.decode_rgba(0)?;
            return Some((w, h, rgba.to_vec()));
        }
        if let Some(rgba) = card.rgba_frames.first() {
            if rgba.len() >= (w as usize) * (h as usize) * 4 {
                return Some((w, h, rgba[..(w as usize) * (h as usize) * 4].to_vec()));
            }
        }
        if let Some(indices) = card.frames.first() {
            let mut rgba = Vec::with_capacity((w as usize) * (h as usize) * 4);
            for &idx in indices.iter().take((w as usize) * (h as usize)) {
                if idx == 0 {
                    rgba.extend_from_slice(&[0, 0, 0, 0]);
                } else {
                    rgba.extend_from_slice(&bundle.palette.slot(idx).albedo_rgba);
                }
            }
            return Some((w, h, rgba));
        }
        None
    }

    /// Exports a crisp nearest-neighbor upscaled transparent RGBA PNG thumbnail directly on CPU
    /// (zero GPU initialization) so list avatars, Reduce Motion, and fallbacks stay zero-VRAM.
    fn export_poster_png(
        bundle: &VoxletWorldBundle,
        poster_path: &Path,
        target_size: u32,
    ) -> Result<Option<(u32, u32)>, String> {
        let Some(card) = bundle.cards.first() else {
            return Ok(None);
        };
        let Some((src_w, src_h, src_rgba)) = decode_card_frame0_rgba(bundle, card) else {
            return Ok(None);
        };

        let clamped_target = target_size.clamp(16, 512);
        let max_src = src_w.max(src_h).max(1);
        let scale = (clamped_target / max_src).max(1);
        let out_w = src_w * scale;
        let out_h = src_h * scale;
        let mut out_rgba = vec![0u8; (out_w as usize) * (out_h as usize) * 4];

        for sy in 0..src_h {
            for sx in 0..src_w {
                let s_off = ((sy * src_w + sx) * 4) as usize;
                let px = &src_rgba[s_off..s_off + 4];
                for dy in 0..scale {
                    let oy = sy * scale + dy;
                    for dx in 0..scale {
                        let ox = sx * scale + dx;
                        let d_off = ((oy * out_w + ox) * 4) as usize;
                        out_rgba[d_off..d_off + 4].copy_from_slice(px);
                    }
                }
            }
        }

        ensure_parent_dir(poster_path)?;
        let mut png_bytes = Vec::new();
        PngEncoder::new(&mut png_bytes)
            .write_image(&out_rgba, out_w, out_h, ExtendedColorType::Rgba8)
            .map_err(|e| format!("failed encoding poster PNG: {e}"))?;
        fs::write(poster_path, &png_bytes).map_err(|e| {
            format!(
                "failed writing poster PNG '{}': {e}",
                poster_path.display()
            )
        })?;
        Ok(Some((out_w, out_h)))
    }

    fn actor_default_clip(actor: &SceneActorSpec) -> &str {
        match &actor.behavior {
            ActorBehavior::Stationary { clip_id, .. } => clip_id.as_str(),
            ActorBehavior::SplinePatrol { walk_clip_id, .. } => walk_clip_id.as_str(),
            ActorBehavior::FormationFollow { active_clip_id, .. } => active_clip_id.as_str(),
        }
    }

    fn summarize_bundle(bundle: &VoxletWorldBundle, file_bytes: usize) -> Value {
        let actors: Vec<Value> = bundle
            .actors
            .iter()
            .map(|a| {
                let rig = bundle.rigs.iter().find(|r| r.id == a.rig_id);
                let clips: Vec<&str> = rig
                    .map(|r| r.clips.iter().map(|c| c.id.as_str()).collect())
                    .unwrap_or_default();
                let sockets: Vec<Value> = rig
                    .map(|r| {
                        r.sockets
                            .iter()
                            .map(|s| {
                                json!({
                                    "id": s.id,
                                    "label": s.label,
                                    "category": s.category,
                                    "default_part_id": s.default_part_id,
                                    "options": s.allowed_parts.iter().map(|p| &p.id).collect::<Vec<_>>(),
                                })
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                json!({
                    "id": a.id,
                    "rig_id": a.rig_id,
                    "active_clip": actor_default_clip(a),
                    "clips": clips,
                    "sockets": sockets,
                })
            })
            .collect();

        json!({
            "bundle_id": bundle.meta.id,
            "title": bundle.meta.title,
            "file_bytes": file_bytes,
            "actors": actors,
            "camera_presets": bundle.camera_presets.iter().map(|p| &p.id).collect::<Vec<_>>(),
            "counts": {
                "actors": bundle.actors.len(),
                "bricks": bundle.bricks.len(),
                "cards": bundle.cards.len(),
                "card_frames": bundle.cards.iter().map(|c| c.frame_count()).sum::<usize>(),
                "surfels": bundle.surfels.len(),
                "surfel_points": bundle.surfels.iter().map(|s| s.point_count()).sum::<usize>(),
            }
        })
    }

    fn run_request(req: CompilerRequest) -> Result<Value, String> {
        let limits = VoxletLimits::default();
        match req {
            CompilerRequest::CraftPixel {
                recipe,
                out_vxc_path,
                poster_png_path,
                poster_size,
            } => {
                let (vxc_bytes, rep) =
                    craft_pixel_grid_to_vxc(&recipe).map_err(|e| e.to_string())?;
                let out_path = Path::new(&out_vxc_path);
                ensure_parent_dir(out_path)?;
                fs::write(out_path, &vxc_bytes).map_err(|e| {
                    format!("failed writing '{}': {e}", out_path.display())
                })?;

                let bundle = VoxletWorldBundle::decode_vxc(&vxc_bytes, &limits)
                    .map_err(|e| format!("failed decoding generated .vxc: {e}"))?;
                let poster = if let Some(ref p_str) = poster_png_path {
                    export_poster_png(&bundle, Path::new(p_str), poster_size.unwrap_or(160))?
                } else {
                    None
                };

                Ok(json!({
                    "ok": true,
                    "op": "craft_pixel",
                    "id": recipe.id,
                    "out_vxc_path": out_vxc_path,
                    "vxc_bytes": vxc_bytes.len(),
                    "frame_count": rep.frame_count,
                    "frame_size": rep.frame_size,
                    "clip_ids": rep.clip_ids,
                    "poster_png_path": poster.and(poster_png_path),
                    "poster_size": poster.map(|(w, h)| [w, h]),
                    "summary": summarize_bundle(&bundle, vxc_bytes.len()),
                }))
            }
            CompilerRequest::ConvertImage {
                input_path,
                out_vxc_path,
                poster_png_path,
                poster_size,
                id,
                target_height,
                mode,
                palette_colors,
                outline_expand,
                dither_strength,
                bg_tolerance,
                grid,
                auto_slice,
                clips,
                fps,
            } => {
                let in_path = Path::new(&input_path);
                let out_path = Path::new(&out_vxc_path);
                let resolved_id = id
                    .filter(|s| !s.trim().is_empty())
                    .or_else(|| {
                        in_path
                            .file_stem()
                            .and_then(|s| s.to_str())
                            .map(str::to_string)
                    })
                    .unwrap_or_else(|| "mobile_sprite".to_string());

                let (vxc_bytes, frame_count, frame_size, clip_ids) =
                    if grid.is_some() || auto_slice.unwrap_or(false) {
                        let parsed_grid = match grid.as_deref() {
                            Some(g) => {
                                let parts: Vec<&str> = g.split(['x', 'X']).collect();
                                if parts.len() != 2 {
                                    return Err(format!(
                                        "invalid grid '{g}' (expected 'COLSxROWS', e.g. '4x2')"
                                    ));
                                }
                                let c = parts[0]
                                    .trim()
                                    .parse::<u32>()
                                    .map_err(|_| format!("invalid grid cols in '{g}'"))?;
                                let r = parts[1]
                                    .trim()
                                    .parse::<u32>()
                                    .map_err(|_| format!("invalid grid rows in '{g}'"))?;
                                if c == 0 || r == 0 {
                                    return Err(format!("grid dimensions must be > 0 in '{g}'"));
                                }
                                Some((c, r))
                            }
                            None => None,
                        };
                        let parsed_clips = match clips.as_deref() {
                            Some(s) if !s.trim().is_empty() => parse_clip_specs(s)?,
                            _ => Vec::new(),
                        };
                        let stage = ScopedTempDir::create_next_to(out_path, "sheet")?;
                        let pack_dir = stage.path().join("pack");
                        let scene_dir = stage.path().join("scene");
                        let opts = DissectSpriteOptions {
                            id: resolved_id.clone(),
                            grid: parsed_grid,
                            auto_slice: auto_slice.unwrap_or(false),
                            target_height: target_height.unwrap_or(96).max(8),
                            clips: parsed_clips,
                            fps: fps.unwrap_or(6.0).max(0.5),
                            bg_tolerance: bg_tolerance.unwrap_or(38.0).max(0.0),
                            ..DissectSpriteOptions::default()
                        };
                        let rep = dissect_spritesheet_to_pack(
                            in_path,
                            &pack_dir,
                            Some(scene_dir.as_path()),
                            &opts,
                        )
                        .map_err(|e| e.to_string())?;
                        let compiled = compile_scene_file(&scene_dir.join("scene.json"), &limits)
                            .map_err(|e| e.to_string())?;
                        let bytes = compiled.encode_vxc().map_err(|e| e.to_string())?;
                        (bytes, rep.frame_count, rep.frame_size, rep.clip_ids)
                    } else {
                        let raw = fs::read(in_path).map_err(|e| {
                            format!("failed reading image '{}': {e}", in_path.display())
                        })?;
                        let downscale_mode = match mode.as_deref().unwrap_or("contrast") {
                            "contrast" => PixelDownscaleMode::Contrast,
                            "lanczos" => PixelDownscaleMode::Lanczos,
                            "nearest" => PixelDownscaleMode::Nearest,
                            "center" => PixelDownscaleMode::Center,
                            other => {
                                return Err(format!(
                                    "invalid mode '{other}' (expected contrast|lanczos|nearest|center)"
                                ));
                            }
                        };
                        let mut opts = ImageConvertOptions {
                            id: resolved_id.clone(),
                            pixelize: PixelizeConfig {
                                mode: downscale_mode,
                                target_height: Some(target_height.unwrap_or(96).max(8)),
                                ..PixelizeConfig::default()
                            },
                            ..ImageConvertOptions::default()
                        };
                        if let Some(pc) = palette_colors {
                            opts.pixelize.palette_colors = Some(pc.clamp(2, 256));
                        }
                        if let Some(oe) = outline_expand {
                            opts.pixelize.outline_expand = oe.clamp(0.0, 1.0);
                        }
                        if let Some(ds) = dither_strength {
                            opts.pixelize.dither_strength = ds.clamp(0.0, 1.0);
                        }
                        if let Some(bt) = bg_tolerance {
                            opts.pixelize.bg_tolerance = bt.max(0.0);
                        }
                        let (bytes, rep) =
                            convert_image_bytes_to_vxc(&raw, &opts).map_err(|e| e.to_string())?;
                        (
                            bytes,
                            1usize,
                            [rep.width, rep.height],
                            vec!["idle".to_string()],
                        )
                    };

                ensure_parent_dir(out_path)?;
                fs::write(out_path, &vxc_bytes).map_err(|e| {
                    format!("failed writing '{}': {e}", out_path.display())
                })?;

                let bundle = VoxletWorldBundle::decode_vxc(&vxc_bytes, &limits)
                    .map_err(|e| format!("failed decoding generated .vxc: {e}"))?;
                let poster = if let Some(ref p_str) = poster_png_path {
                    export_poster_png(&bundle, Path::new(p_str), poster_size.unwrap_or(160))?
                } else {
                    None
                };

                Ok(json!({
                    "ok": true,
                    "op": "convert_image",
                    "id": resolved_id,
                    "out_vxc_path": out_vxc_path,
                    "vxc_bytes": vxc_bytes.len(),
                    "frame_count": frame_count,
                    "frame_size": frame_size,
                    "clip_ids": clip_ids,
                    "poster_png_path": poster.and(poster_png_path),
                    "poster_size": poster.map(|(w, h)| [w, h]),
                    "summary": summarize_bundle(&bundle, vxc_bytes.len()),
                }))
            }
            CompilerRequest::ConvertMesh {
                input_path,
                out_vxc_path,
                id,
                resolution,
                representation,
                surfel_outline,
                retarget_presets,
                attach_modular_sockets,
            } => {
                let in_path = Path::new(&input_path);
                let out_path = Path::new(&out_vxc_path);
                let resolved_id = id
                    .filter(|s| !s.trim().is_empty())
                    .or_else(|| {
                        in_path
                            .file_stem()
                            .and_then(|s| s.to_str())
                            .map(str::to_string)
                    })
                    .unwrap_or_else(|| "mobile_mesh".to_string());
                let res = resolution.unwrap_or(160).clamp(16, 384);
                let rep = match representation.as_deref().unwrap_or("surfel") {
                    "sparse_voxel" | "sparse-voxel" => MeshRepresentation::SparseVoxel,
                    "surfel" => MeshRepresentation::Surfel,
                    other => {
                        return Err(format!(
                            "invalid representation '{other}' (expected sparse_voxel|surfel)"
                        ));
                    }
                };
                let outline = surfel_outline.unwrap_or(false);
                let retarget = retarget_presets.unwrap_or(true);
                let sockets = attach_modular_sockets.unwrap_or(false);
                let ext = in_path
                    .extension()
                    .and_then(|s| s.to_str())
                    .map(str::to_ascii_lowercase)
                    .unwrap_or_default();

                let (vxc_bytes, dims, active_voxels) = if ext == "obj" || sockets {
                    let anim_opts = BakeAnimOptions {
                        representation: rep,
                        surfel_outline: outline,
                        retarget_presets: retarget,
                        attach_modular_sockets: sockets,
                        ..BakeAnimOptions::default()
                    };
                    let (_, compiled, report) = bake_mesh_assets(in_path, &resolved_id, res, &anim_opts)
                        .map_err(|e| e.to_string())?;
                    compiled.validate_limits(&limits).map_err(|e| e.to_string())?;
                    let bytes = compiled.encode_vxc().map_err(|e| e.to_string())?;
                    (bytes, report.brick_dims, report.active_voxels)
                } else {
                    let raw = fs::read(in_path).map_err(|e| {
                        format!("failed reading mesh '{}': {e}", in_path.display())
                    })?;
                    let (bytes, report) = convert_glb_bytes_to_vxc_with_representation(
                        &raw, &resolved_id, res, rep, outline, retarget,
                    )
                    .map_err(|e| e.to_string())?;
                    (bytes, report.dims, report.active_voxels)
                };

                let bundle = VoxletWorldBundle::decode_vxc(&vxc_bytes, &limits)
                    .map_err(|e| format!("failed decoding generated .vxc: {e}"))?;
                ensure_parent_dir(out_path)?;
                fs::write(out_path, &vxc_bytes).map_err(|e| {
                    format!("failed writing '{}': {e}", out_path.display())
                })?;

                Ok(json!({
                    "ok": true,
                    "op": "convert_mesh",
                    "id": resolved_id,
                    "out_vxc_path": out_vxc_path,
                    "vxc_bytes": vxc_bytes.len(),
                    "dims": dims,
                    "active_voxels": active_voxels,
                    "summary": summarize_bundle(&bundle, vxc_bytes.len()),
                }))
            }
            CompilerRequest::InspectBundle { vxc_path } => {
                let raw = fs::read(&vxc_path)
                    .map_err(|e| format!("failed reading '{vxc_path}': {e}"))?;
                let bundle = VoxletWorldBundle::decode_vxc(&raw, &limits)
                    .map_err(|e| format!("failed decoding '{vxc_path}': {e}"))?;
                Ok(json!({
                    "ok": true,
                    "op": "inspect_bundle",
                    "vxc_path": vxc_path,
                    "summary": summarize_bundle(&bundle, raw.len()),
                }))
            }
            CompilerRequest::ValidateBundle {
                vxc_path,
                strict_spatial,
            } => {
                let raw = fs::read(&vxc_path)
                    .map_err(|e| format!("failed reading '{vxc_path}': {e}"))?;
                let bundle = VoxletWorldBundle::decode_vxc(&raw, &limits)
                    .map_err(|e| format!("failed decoding '{vxc_path}': {e}"))?;
                let mut rep = validate_world_bundle(&bundle, &limits);
                let spatial = validate_world_spatial(&bundle, strict_spatial.unwrap_or(false));
                rep.errors.extend(spatial.errors);
                rep.warnings.extend(spatial.warnings);
                Ok(json!({
                    "ok": true,
                    "op": "validate_bundle",
                    "vxc_path": vxc_path,
                    "valid": rep.is_valid(),
                    "errors": rep.errors,
                    "warnings": rep.warnings,
                }))
            }
        }
    }

    pub fn execute(request_json: &str) -> String {
        let parsed = match serde_json::from_str::<CompilerRequest>(request_json) {
            Ok(req) => req,
            Err(e) => {
                return json!({
                    "ok": false,
                    "error": format!("invalid compiler request JSON: {e}")
                })
                .to_string();
            }
        };
        match run_request(parsed) {
            Ok(val) => val.to_string(),
            Err(msg) => json!({ "ok": false, "error": msg }).to_string(),
        }
    }
}

/// Executes a single environment-independent on-device compiler request JSON and returns JSON.
pub fn execute_compiler_json(request_json: &str) -> String {
    #[cfg(feature = "native-compiler")]
    {
        impl_enabled::execute(request_json)
    }
    #[cfg(not(feature = "native-compiler"))]
    {
        let _ = request_json;
        serde_json::json!({
            "ok": false,
            "error": "native-compiler feature is not enabled in this voxlet-ffi build"
        })
        .to_string()
    }
}

#[cfg(all(test, feature = "native-compiler"))]
mod tests {
    use super::execute_compiler_json;
    use serde_json::{json, Value};

    #[test]
    fn craft_pixel_writes_vxc_transparent_poster_and_inspect_roundtrips() {
        let tmp = std::env::temp_dir().join(format!(
            "voxlet-ffi-mobile-compiler-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let vxc_path = tmp.join("avatar.vxc");
        let poster_path = tmp.join("avatar_poster.png");
        let req = json!({
            "op": "craft_pixel",
            "out_vxc_path": vxc_path.display().to_string(),
            "poster_png_path": poster_path.display().to_string(),
            "poster_size": 128,
            "recipe": {
                "id": "cherry_bot",
                "world_height_voxels": 20.0,
                "fps": 6.0,
                "mirror_x": true,
                "auto_outline": "#161b2e",
                "padding": 1,
                "indexed_delta": true,
                "palette": {
                    "c": "#38e8ff",
                    "w": "#f4f7ff",
                    "p": "#ff6b9d"
                },
                "frames": [
                    ["..ww", ".wcc", ".wpp", "..ww"],
                    ["..ww", ".wpc", ".wcc", "..ww"]
                ],
                "clips": [
                    { "id": "idle", "start_frame": 0, "end_frame_incl": 1, "fps": 4.0 }
                ]
            }
        });

        let resp: Value = serde_json::from_str(&execute_compiler_json(&req.to_string())).unwrap();
        assert_eq!(resp["ok"], true, "unexpected error: {resp}");
        assert!(vxc_path.exists());
        assert!(poster_path.exists());
        assert_eq!(resp["summary"]["actors"][0]["active_clip"], "idle");

        // Verify transparent PNG poster decoded cleanly with integer-upscaled sharp dimensions.
        let poster_img = image::open(&poster_path).unwrap().to_rgba8();
        assert!(poster_img.width() >= 64 && poster_img.height() >= 64);
        assert!(poster_img.pixels().any(|p| p[3] == 0), "expected transparent background");
        assert!(poster_img.pixels().any(|p| p[3] == 255), "expected opaque sprite pixels");

        // Verify inspect_bundle and validate_bundle on the generated file.
        let insp: Value = serde_json::from_str(&execute_compiler_json(
            &json!({ "op": "inspect_bundle", "vxc_path": vxc_path.display().to_string() })
                .to_string(),
        ))
        .unwrap();
        assert_eq!(insp["ok"], true);
        assert_eq!(insp["summary"]["counts"]["actors"], 1);

        let val: Value = serde_json::from_str(&execute_compiler_json(
            &json!({ "op": "validate_bundle", "vxc_path": vxc_path.display().to_string(), "strict_spatial": true })
                .to_string(),
        ))
        .unwrap();
        assert_eq!(val["ok"], true);
        assert_eq!(val["valid"], true);

        // Verify convert_image roundtrips using the poster PNG as input (offline photo -> dynamic avatar).
        let img_vxc = tmp.join("from_photo.vxc");
        let img_poster = tmp.join("from_photo_poster.png");
        let conv: Value = serde_json::from_str(&execute_compiler_json(
            &json!({
                "op": "convert_image",
                "input_path": poster_path.display().to_string(),
                "out_vxc_path": img_vxc.display().to_string(),
                "poster_png_path": img_poster.display().to_string(),
                "id": "photo_avatar",
                "target_height": 48,
                "palette_colors": 32
            })
            .to_string(),
        ))
        .unwrap();
        assert_eq!(conv["ok"], true, "convert_image failed: {conv}");
        assert!(img_vxc.exists());
        assert!(img_poster.exists());

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn obj_compilation_returns_decodable_scene_and_actual_clips() {
        let tmp = std::env::temp_dir().join(format!("voxlet-obj-{}", std::process::id()));
        std::fs::create_dir_all(&tmp).unwrap();
        let input = tmp.join("sheet.obj");
        let output = tmp.join("sheet.vxc");
        std::fs::write(&input, "v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n").unwrap();
        for representation in ["surfel", "sparse_voxel"] {
            let req = json!({
                "op": "convert_mesh", "input_path": input, "out_vxc_path": output,
                "resolution": 24, "representation": representation,
            });
            let res: Value = serde_json::from_str(&execute_compiler_json(&req.to_string())).unwrap();
            assert_eq!(res["ok"], true, "{res}");
            assert_eq!(res["summary"]["actors"][0]["clips"], json!(["turntable", "stand"]));
            assert!(std::fs::read(&output).unwrap().starts_with(b"VXC1"));
        }
        std::fs::remove_dir_all(tmp).unwrap();
    }

    #[test]
    fn invalid_request_returns_structured_error_without_panicking() {
        let resp: Value = serde_json::from_str(&execute_compiler_json("{not json")).unwrap();
        assert_eq!(resp["ok"], false);
        assert!(resp["error"].as_str().unwrap().contains("invalid compiler request JSON"));
    }
}
