//! Unified CLI Command Registry (`voxlet_cli::commands`).
//!
//! Single source of truth for command dispatch, grouped `--help` / `<cmd> --help` generation,
//! shared bundle loaders, one-step `.vxc` compilation, and compact host-integration summaries.

mod bake_mesh;
mod batch;
mod bench;
mod build;
mod check;
mod craft_pixel;
mod dissect_layers;
mod dissect_sprite;
mod dissect_video;
mod effects;
mod entity;
mod image;
mod inspect;
mod mcp;
mod pack_build;
mod render_qa;
mod render_video;
mod rig_live;
pub(crate) mod schema;
mod setup;
mod video;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::{json, Value};
use voxlet_compiler::{compile_scene_file, validate_world_bundle};
use voxlet_format::{VoxletLimits, VoxletWorldBundle, VXPACK_MAGIC};

pub struct CommandSpec {
    pub name: &'static str,
    pub category: &'static str,
    pub usage: &'static str,
    pub summary: &'static str,
    pub examples: &'static [&'static str],
    pub run: fn(&[String]) -> Result<(), String>,
}

const CATEGORIES: &[(&str, &str)] = &[
    (
        "craft",
        "1. Craft & Import Assets (one-step --out-vxc supported across all builders)",
    ),
    ("compose", "2. Compose Scenes, Packs & Native Media"),
    ("inspect", "3. Schemas, Inspection & Quality Gates"),
    ("export", "4. Video Export & AI Agent Runtime"),
];

/// Authoritative registry of all `voxlet` CLI subcommands.
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        name: "craft-pixel",
        category: "craft",
        usage: "craft-pixel <recipe.json> [--out-vxc <bundle.vxc> | --out-pack <dir> --out-scene <dir>] [--id <name>] [--json]",
        summary: "Zero-image L0 compiler: craft animated sprites/props from declarative ASCII pixel grids",
        examples: &[
            "voxlet schema pixel-grid --example > pet.json",
            "voxlet craft-pixel pet.json --out-vxc target/pet.vxc --json",
        ],
        run: craft_pixel::run,
    },
    CommandSpec {
        name: "dissect-sprite",
        category: "craft",
        usage: "dissect-sprite <image|dir.vxasset | --action clip:src[:manifest] ... | --from-dir <dir>> [--out-vxc <bundle.vxc> | --out-pack <dir> --out-scene <dir>] [--id <name> --grid CxR|--auto-slice --clips idle:0-3,... --target-height 160 --world-height 28 --fps 6 --output-fps <F> --stride 1 --max-frames <N> --align auto|union|per-frame --bg-tolerance 38 --pixelize-mode contrast|lanczos|nearest|center --outline-expand 0.55 --palette-colors <K> --palette-ref <anchor> --indexed-delta --matting-cmd <cmd> --export-normal-map --json]\n  --hand-drawn preserves an sRGB RGBA8 PNG or exact --grid without cropping, keying, resizing or quantization",
        summary: "Dissect 2D spritesheets, .vxasset folders, or multi-state directories into RGBA8 / indexed-delta sprites",
        examples: &[
            "voxlet dissect-sprite artwork.png --hand-drawn --out-vxc target/artwork.vxc --json",
            "voxlet dissect-sprite sheet.png --grid 4x2 --clips idle:0-3,walk:4-7 --out-vxc target/hero.vxc --json",
            "voxlet dissect-sprite --action idle:idle.webp:idle.json --output-fps 12 --out-vxc target/pet.vxc",
        ],
        run: dissect_sprite::run,
    },
    CommandSpec {
        name: "dissect-video",
        category: "craft",
        usage: "dissect-video <video.mp4|webm|gif | --action clip:video.mp4 ...> [--out-vxc <bundle.vxc> | --out-pack <dir> --out-scene <dir>] [--id <name> --fps 24 --max-frames 240 --auto-loop --min-loop-frames <N> --max-loop-frames <N> --target-height 160 --world-height 28 --pixelize-mode contrast --outline-expand 0.55 --palette-colors <K> --palette-ref <anchor> --bg-tolerance 38 --matting-cmd <cmd> --align auto|union|per-frame --json]",
        summary: "Turn video/GIF clips into 256-color indexed-delta pixel sprites (for native-res video layers use `voxlet video`)",
        examples: &[
            "voxlet dissect-video walk.mp4 --fps 16 --auto-loop --out-vxc target/walker.vxc --json",
            "voxlet dissect-video --action idle:idle.mp4 --action wave:wave.mp4 --out-vxc target/pet.vxc",
        ],
        run: dissect_video::run,
    },
    CommandSpec {
        name: "dissect-layers",
        category: "craft",
        usage: "dissect-layers <--layer <name:path:y:z:h[:sway]> ... | --from-image <img.png> [--auto-layers 3 --depth-cmd <cmd>]> [--out-vxc <bundle.vxc> | --out-pack <dir> --out-scene <dir>] [--id <name> --bg-tolerance 38 --matting-cmd <cmd> --export-normal-map --json]",
        summary: "Create animated cutouts from image layers or a single image with optional depth mapping",
        examples: &[
            "voxlet dissect-layers --from-image art.png --auto-layers 3 --out-vxc target/diorama.vxc --json",
            "voxlet dissect-layers --layer bg:bg.png:12:0:36:0.01 --layer fg:fg.png:0:0:22:0.03 --out-vxc target/scene.vxc",
        ],
        run: dissect_layers::run,
    },
    CommandSpec {
        name: "bake-mesh",
        category: "craft",
        usage: "bake-mesh <model.glb|model.vrm|model.obj> [--out-vxc <scene.vxc> | --out-pack <pack.vxpack> --out-scene <scene.vxc>] [--id <name> --resolution 128 --representation sparse-voxel|surfel --surfel-outline --max-surfels <N> --anim-mode auto|static|parts|frames --retarget-presets --retarget-clip <anim.glb> --attach-modular-sockets --auto-rig-cmd <cmd> --editable-out <project> --json]\n       bake-mesh <model.glb|model.vrm|model.obj> --inspect-editable [--static-parts <selection.json>] [--id <name> --resolution 128 --max-surfels <N> --json]\n       bake-mesh <model.glb|model.vrm> --static-parts <selection.json> --editable-out <project> [--id <name> --resolution 128 --max-surfels <N> --json]",
        summary: "Bake textured 3D meshes into 2-level sparse PBR micro-voxel shells or hollow 4-bone skinned Surfel shells",
        examples: &[
            "voxlet bake-mesh hero.glb --representation surfel --retarget-presets --out-vxc target/hero.vxc --json",
            "voxlet bake-mesh prop.obj --resolution 128 --out-pack target/prop.vxpack --out-scene target/prop.vxc",
            "voxlet bake-mesh model.glb --inspect-editable --json",
            "voxlet bake-mesh model.glb --static-parts parts.json --editable-out target/rest --json",
        ],
        run: bake_mesh::run,
    },
    CommandSpec {
        name: "entity",
        category: "craft",
        usage: entity::USAGE,
        summary: "Build, query and edit pixel and surface entities, including L0-L4 manifests and storyboards",
        examples: &[
            "voxlet entity build examples/authoring/inspector/entity.json --out target/inspector --checks examples/authoring/inspector/checks.json",
            "voxlet entity init hero --out hero/entity.json --anchor hero.png",
            "voxlet entity build hero/entity.json --out target/hero --qa",
            "voxlet entity query target/inspector",
        ],
        run: entity::run,
    },
    CommandSpec {
        name: "build",
        category: "compose",
        usage: "build <scene.json | input.vxc> --out <bundle.vxc> [--grid-edits <edits.json>] [--compact] [--json]",
        summary: "Build a .vxc scene. --compact adds lossless surface and motion layouts requiring a compatible reader",
        examples: &[
            "voxlet build examples/packs/shanhai-dex/creatures/jiuwei/scene.json --out target/jiuwei.vxc --json",
            "voxlet build input.vxc --compact --out target/compact.vxc",
            "voxlet build input.vxc --grid-edits changes.json --out target/edited.vxc",
        ],
        run: build::run,
    },
    CommandSpec {
        name: "pack-build",
        category: "compose",
        usage: "pack-build <pack.json | pack_dir> --out <pack.vxpack>",
        summary: "Validate and pack a reusable Asset Pack into LZ4 .vxpack",
        examples: &[
            "voxlet pack-build examples/packs/shanhai-dex/creatures/jiuwei/pack.vxpack --out target/jiuwei.vxpack",
        ],
        run: pack_build::run,
    },
    CommandSpec {
        name: "batch",
        category: "compose",
        usage: "batch <manifest.json> --out <dir> [--jobs <N>] [--render-qa] [--qa-size 360] [--bench-frames 60] [--upscale 2]",
        summary: "Run multi-core heterogeneous asset factory via PipelineRegistry",
        examples: &[
            "voxlet schema batch-manifest --example > manifest.json",
            "voxlet batch manifest.json --out target/factory --render-qa",
        ],
        run: batch::run,
    },
    CommandSpec {
        name: "image",
        category: "compose",
        usage: "image dissect <image.png|jpg|webp> --out <dir.vxasset> [--id <name> --entity <id> --tag <tag> --key-bg --bg-tolerance <N> --anchor centroid|bottom-center|top-left --adapter-bin <prog> --adapter-arg <arg> --pad <px>]",
        summary: "Dissect an image into a native-resolution standalone .vxasset",
        examples: &[
            "voxlet image dissect art.png --out target/art.vxasset --key-bg",
        ],
        run: image::run,
    },
    CommandSpec {
        name: "video",
        category: "compose",
        usage: video::USAGE,
        summary: "Review, extract, render and publish native-resolution video layers (.vxvideo, NOT pixel sprites)",
        examples: &[
            "voxlet video open input.mp4 --out target/proj.vxvideo",
            "voxlet video render target/proj.vxvideo --out target/out.mp4",
        ],
        run: video::run,
    },
    CommandSpec {
        name: "effects",
        category: "compose",
        usage: "effects [<fx.json> ...] [--scene <bundle.vxc | scene.json>] [--example] [--drop-id <id> ...] [--replace-clips] [--shift-ms <i64>] [--out <file.json>] [--json]",
        summary: "Author, combine, transform, and GPU-free check independent EffectCommand JSON arrays",
        examples: &[
            "voxlet effects --example > fx.json",
            "voxlet effects fx.json --scene target/pet.vxc --json",
            "voxlet effects base.json overlay.json --scene target/pet.vxc --replace-clips --shift-ms 250 --out target/combined.json",
        ],
        run: effects::run,
    },
    CommandSpec {
        name: "schema",
        category: "inspect",
        usage: "schema [<pixel-grid|scene|pack|entity|entity-source|entity-query|entity-edit|planes|storyboard|effects|host-packet|batch-manifest>] [--example | --schema | --list] [--json]",
        summary: "Print JSON Schema and minimal copy-pasteable valid JSON examples for Voxlet recipes & HostPackets",
        examples: &[
            "voxlet schema --list",
            "voxlet schema entity-source --example > entity.json",
            "voxlet schema pixel-grid --example > sprite.json",
            "voxlet schema storyboard --example > reel.json",
        ],
        run: schema::run,
    },
    CommandSpec {
        name: "inspect",
        category: "inspect",
        usage: "inspect <scene.json | bundle.vxc> [--summary | --particle <address-json>] [--json]",
        summary: "Export semantic 3D scene graph, spatial diagnostics, or compact --summary host-integration IDs (actors/clips/sockets/presets)",
        examples: &[
            "voxlet inspect bundle.vxc --summary --json",
            r#"voxlet inspect bundle.vxc --particle '{"rigId":"hero","part":"wing","frame":0,"id":42}'"#,
            "voxlet inspect bundle.vxc --json",
        ],
        run: inspect::run,
    },
    CommandSpec {
        name: "check",
        category: "inspect",
        usage: "check <pack.json | pack.vxpack | scene.json | bundle.vxc | .vxvideo | .vxasset | .vxlib | .vxrig> [--strict-spatial] [--json]",
        summary: "Validate pack/scene schema integrity, references, spatial QA, and VoxletLimits",
        examples: &[
            "voxlet check target/pet.vxc --json",
            "voxlet check examples/packs/shanhai-dex/creatures/jiuwei/scene.json --strict-spatial",
        ],
        run: check::run,
    },
    CommandSpec {
        name: "render-qa",
        category: "inspect",
        usage: "render-qa <bundle.vxc | scene.json | .vxvideo | .vxasset> --out <dir> [--layer <subject>] [--width 1280 --height 640 --upscale 2 --preset <id> --clip <clip_id> --transparent --gif-frames 16 --gif-step-ms 650 --gif-delay-ms 120 --seek-ms 2200 --tour --diag-views --sprite-qa]\n       render-qa <single.vxc | single.vxpack> --hand-drawn --out <dir> [--height <px>]\n       render-qa <asset.vxrig> --out <dir> [--transparent]",
        summary: "Render headless GPU QA stills, 4-panel sheet, 6-view diagnostics, sprite QA JSON/filmstrip & living GIF",
        examples: &[
            "voxlet render-qa target/pet.vxc --out target/qa --sprite-qa --width 640 --height 480",
            "voxlet render-qa target/start.vxc --out target/qa --seek-ms 0 --gif-frames 24 --gif-step-ms 100 --gif-delay-ms 100",
            "voxlet render-qa target/stage.vxc --out target/qa --diag-views",
            "voxlet render-qa target/art.vxc --hand-drawn --out target/proof --height 160",
        ],
        run: render_qa::run,
    },
    CommandSpec {
        name: "bench",
        category: "inspect",
        usage: "bench <bundle.vxc | scene.json> [--actors 820 --frames 180 --target-fps 60 --width 1920 --height 1080 --upscale 2 --surfel-compute --surfel-lod-bias 1.0 --surfel-outline --json]",
        summary: "Measure offscreen pipelined throughput and per-frame sync latency with draw and memory statistics",
        examples: &[
            "voxlet bench target/pet.vxc --frames 60 --json",
            "voxlet bench examples/packs/shanhai-dex/creatures/jiuwei/scene.json --actors 1 --frames 150 --width 520 --height 520 --upscale 1 --json",
        ],
        run: bench::run,
    },
    CommandSpec {
        name: "render-video",
        category: "export",
        usage: "render-video <bundle.vxc | scene.json> --out <path> [--performance <record.json> | --storyboard <sb.json> --clock legacy|exact --fps 30 --duration-ms 4000 --aspect 16:9|9:16|1:1 --upscale 2 --transparent] [--effects <fx.json> --format mp4|webm|mov|gif|webp|png-seq --json]",
        summary: "Render videos, storyboards and recorded performances via headless GPU",
        examples: &[
            "voxlet render-video target/pet.vxc --out target/pet.gif --fps 12 --duration-ms 2000 --json",
            "voxlet render-video target/pet.vxc --effects fx.json --clock exact --out target/pet-fx.mp4",
            "voxlet render-video target/stage.vxc --storyboard reel.json --out target/demo.mp4",
            "voxlet render-video target/stage.vxc --performance show.json --out target/frames --format png-seq",
        ],
        run: render_video::run,
    },
    CommandSpec {
        name: "setup",
        category: "export",
        usage: "setup [--agent codex|claude-code|cursor]",
        summary: "Install the global CLI, link skills and register MCP for detected clients",
        examples: &["npx @voxlet/cli setup --agent codex", "voxlet setup --agent cursor"],
        run: |args| setup::run("setup", args),
    },
    CommandSpec {
        name: "update",
        category: "export",
        usage: "update [--agent codex|claude-code|cursor]",
        summary: "Update the CLI and agent integrations from the latest npm release",
        examples: &["voxlet update"],
        run: |args| setup::run("update", args),
    },
    CommandSpec {
        name: "uninstall",
        category: "export",
        usage: "uninstall",
        summary: "Remove Voxlet-managed skill links, MCP registrations and global CLI",
        examples: &["voxlet uninstall"],
        run: |args| setup::run("uninstall", args),
    },
    CommandSpec {
        name: "rig-live",
        category: "export",
        usage: "rig-live <asset.vxrig> [--out <dir>]",
        summary: "Run an interactive NDJSON live rig session over stdin/stdout with optional GPU frame rendering",
        examples: &[
            "voxlet rig-live character.vxrig",
            "voxlet rig-live character.vxrig --out target/frames",
        ],
        run: rig_live::run,
    },
    CommandSpec {
        name: "rig-edit",
        category: "export",
        usage: "rig-edit <asset.vxrig> --out <dir>\n  voxlet rig-edit <new.vxrig> --out <dir> --migrate <old.vxrig> <source.vxedit> <dest.vxedit>",
        summary: "Run an interactive NDJSON live particle rig editing session over stdin/stdout, or migrate a .vxedit project to a recompiled rig",
        examples: &[
            "voxlet rig-edit character.vxrig --out target/edit",
            "voxlet rig-edit character_v2.vxrig --out target/edit --migrate character_v1.vxrig look_v1.vxedit look_v2.vxedit",
        ],
        run: rig_live::run_edit,
    },
    CommandSpec {
        name: "mcp",
        category: "export",
        usage: "mcp",
        summary: "Run native stdio JSON-RPC 2.0 MCP server with entity tools, scene/schema resources and workflows",
        examples: &[
            "voxlet mcp",
            "npx -y @voxlet/cli mcp",
        ],
        run: mcp::run,
    },
];

pub fn print_usage() {
    eprintln!(
        "Voxlet {} — Compile, inspect and render pixel and voxel assets\n\
         Use `voxlet --version` for the release, `voxlet <command> --help` for examples and `voxlet schema <kind> --example` for JSON templates.",
        env!("CARGO_PKG_VERSION")
    );
    for (cat_id, title) in CATEGORIES {
        eprintln!("\n{title}:");
        for cmd in COMMANDS.iter().filter(|c| c.category == *cat_id) {
            eprintln!("  {:15} {}", cmd.name, cmd.summary);
        }
    }
    eprintln!("\nQuick Decision Tree:");
    eprintln!("  Editable 2D / particles -> voxlet schema entity-source --example > entity.json && voxlet entity build entity.json --out project");
    eprintln!("  Zero-image pixel sprite -> voxlet schema pixel-grid --example > pet.json && voxlet craft-pixel pet.json --out-vxc pet.vxc");
    eprintln!("  2D spritesheet / video  -> voxlet dissect-sprite ... --out-vxc pet.vxc  |  voxlet dissect-video ... --auto-loop --out-vxc pet.vxc");
    eprintln!("  3D .glb / .vrm / .obj   -> voxlet bake-mesh hero.glb --representation surfel --retarget-presets --out-vxc hero.vxc");
    eprintln!("  Inspect IDs for Web/RN  -> voxlet inspect hero.vxc --summary --json");
}

pub fn print_command_help(name: &str) -> Result<(), String> {
    let spec = COMMANDS
        .iter()
        .find(|c| c.name == name)
        .ok_or_else(|| format!("unknown command '{name}' (run 'voxlet --help' for usage)"))?;
    println!(
        "voxlet {}\n\n  {}\n\nUsage:\n  voxlet {}",
        spec.name, spec.summary, spec.usage
    );
    if !spec.examples.is_empty() {
        println!("\nExamples:");
        for ex in spec.examples {
            println!("  {ex}");
        }
    }
    Ok(())
}

pub fn dispatch(name: &str, args: &[String]) -> Result<(), String> {
    let spec = COMMANDS
        .iter()
        .find(|c| c.name == name)
        .ok_or_else(|| format!("unknown command '{name}' (run 'voxlet --help' for usage)"))?;
    if args.iter().any(|a| a == "-h" || a == "--help") {
        return print_command_help(name);
    }
    (spec.run)(args)
}

/// Never replace a reviewed image or a handed-off source. Exact retries are safe.
fn write_once(path: &Path, bytes: &[u8]) -> Result<(), String> {
    use std::io::{ErrorKind, Write};
    let write = || -> std::io::Result<()> {
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            fs::create_dir_all(parent)?;
        }
        match fs::File::create_new(path) {
            Ok(mut file) => file.write_all(bytes),
            Err(e)
                if e.kind() == ErrorKind::AlreadyExists
                    && fs::symlink_metadata(path)
                        .is_ok_and(|m| m.is_file() && m.len() == bytes.len() as u64)
                    && fs::read(path).is_ok_and(|b| b == bytes) =>
            {
                Ok(())
            }
            Err(e) => Err(e),
        }
    };
    write().map_err(|e| format!("cannot save '{}': {e}", path.display()))
}

static TEMP_WORK_SEQ: AtomicU64 = AtomicU64::new(0);

/// RAII temporary workspace used by one-step `--out-vxc` CLI builds when `--out-pack`/`--out-scene` are omitted.
pub(crate) struct TempWorkDir(pub PathBuf);

impl TempWorkDir {
    pub fn new(prefix: &str) -> Result<Self, String> {
        let seq = TEMP_WORK_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("voxlet-{prefix}-{}-{seq}", std::process::id()));
        fs::create_dir_all(&dir)
            .map_err(|e| format!("failed creating temp workspace '{}': {e}", dir.display()))?;
        Ok(Self(dir))
    }
}

impl Drop for TempWorkDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Compiles `<scene_dir>/scene.json`, validates limits, and writes a `.vxc` bundle to `out_vxc`.
pub(crate) fn compile_scene_dir_to_vxc(
    scene_dir: &Path,
    out_vxc: &Path,
) -> Result<(VoxletWorldBundle, usize), String> {
    let limits = VoxletLimits::default();
    let scene_json = scene_dir.join("scene.json");
    let bundle = compile_scene_file(&scene_json, &limits).map_err(|e| e.to_string())?;
    let report = validate_world_bundle(&bundle, &limits);
    if !report.is_valid() {
        return Err(format!(
            "scene validation failed with {} error(s):\n  {}",
            report.errors.len(),
            report.errors.join("\n  ")
        ));
    }
    let encoded = bundle.encode_vxc().map_err(|e| e.to_string())?;
    if let Some(parent) = out_vxc.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("failed creating '{}': {e}", parent.display()))?;
        }
    }
    fs::write(out_vxc, &encoded)
        .map_err(|e| format!("failed writing '{}': {e}", out_vxc.display()))?;
    Ok((bundle, encoded.len()))
}

/// Compact host-integration summary shared by `voxlet inspect --summary` and MCP `voxlet://scene/summary`.
pub(crate) fn bundle_summary_json(bundle: &VoxletWorldBundle, source_path: Option<&str>) -> Value {
    let (schema_version, file_bytes) = source_path
        .and_then(|p| fs::read(p).ok())
        .map(|bytes| {
            let ver = if bytes.len() >= 6 && bytes[0..4] == *b"VXC1" {
                Some(u16::from_le_bytes([bytes[4], bytes[5]]))
            } else {
                None
            };
            (ver, Some(bytes.len()))
        })
        .unwrap_or((None, None));

    let inventory = bundle.rig_inventory();
    let actors: Vec<Value> = bundle
        .actors
        .iter()
        .map(|a| {
            let rig = inventory.get(a.rig_id.as_str());
            let clips = rig.map(|r| r.clips.as_slice()).unwrap_or_default();
            let sockets = rig.map(|r| r.sockets.as_slice()).unwrap_or_default();
            json!({
                "id": a.id,
                "rig_id": a.rig_id,
                "active_clip": a.initial_clip_id(),
                "sync_group": a.behavior.sync_group(),
                "phase_ms": a.behavior.phase_ms(),
                "position": a.initial_position,
                "scale": a.scale,
                "clips": clips,
                "sockets": sockets,
            })
        })
        .collect();

    let rigs: Vec<Value> = bundle
        .rigs
        .iter()
        .map(|r| {
            let mut parts = r
                .bones
                .iter()
                .filter_map(|bone| {
                    let voxlet_format::BoneVisual::PixelCard { card_id, .. } = &bone.visual else {
                        return None;
                    };
                    Some(json!({"part": bone.id, "cardId": card_id}))
                })
                .collect::<Vec<_>>();
            if let Some(live) = r.extensions.as_ref().and_then(|e| e.live_layers.as_ref()) {
                parts.extend(live.layers.iter().filter_map(|layer| {
                    let bone = r.bones.get(usize::from(layer.bone_index))?;
                    Some(json!({
                        "part": bone.id, "canvas": live.canvas,
                        "drawings": layer.frames.iter().map(|tile| json!({
                            "cardId": tile.card_id, "origin": tile.origin,
                        })).collect::<Vec<_>>()
                    }))
                }));
            }
            json!({
                "id": r.id,
                "bones": r.bones.len(),
                "gridParts": parts,
                "clips": r.clips.iter().map(|c| &c.id).collect::<Vec<_>>(),
                "sockets": r.sockets.iter().map(|s| &s.id).collect::<Vec<_>>(),
            })
        })
        .collect();

    let packet = bundle.actors.iter().find_map(|actor| {
        let rig = inventory.get(actor.rig_id.as_str())?;
        let clip = rig
            .clips
            .iter()
            .find(|c| c.id == actor.initial_clip_id())
            .or_else(|| rig.clips.first())?;
        Some(json!({"cmd": "playActorClip", "actor_id": actor.id, "clip_id": clip.id}))
    });
    let prop = packet
        .as_ref()
        .map(|p| format!(" packet={{{p}}}"))
        .unwrap_or_default();
    let bundle_ref = json!(source_path.unwrap_or("/scene.vxc"));

    json!({
        "bundle_id": bundle.meta.id,
        "title": bundle.meta.title,
        "source_path": source_path,
        "schema_version": schema_version,
        "file_bytes": file_bytes,
        "counts": {
            "chunks": bundle.chunks.len(),
            "bricks": bundle.bricks.len(),
            "cards": bundle.cards.len(),
            "card_frames": bundle.cards.iter().map(|c| c.frame_count()).sum::<usize>(),
            "surfels": bundle.surfels.len(),
            "surfel_points": bundle.surfels.iter().map(|s| s.point_count()).sum::<usize>(),
            "rigs": bundle.rigs.len(),
            "actors": bundle.actors.len(),
            "camera_presets": bundle.camera_presets.len(),
        },
        "actors": actors,
        "rigs": rigs,
        "grids": bundle.cards.iter().map(|card| json!({
            "cardId": card.id, "size": [card.width, card.height], "frames": card.frame_count(), "codec": card.codec_name(),
        })).collect::<Vec<_>>(),
        "camera_presets": bundle.camera_presets.iter().map(|p| &p.id).collect::<Vec<_>>(),
        "quick_embed": {
            "web_tsx": format!("<VoxletStage bundleUrl={{{bundle_ref}}}{prop} />"),
            "host_packet_example": packet
        }
    })
}

pub(crate) fn load_or_compile_world(path_str: &str) -> Result<VoxletWorldBundle, String> {
    let path = Path::new(path_str);
    let bytes = fs::read(path).map_err(|e| format!("failed to read '{}': {e}", path.display()))?;
    read_or_compile_world(path, &bytes)
}

fn read_or_compile_world(path: &Path, bytes: &[u8]) -> Result<VoxletWorldBundle, String> {
    if bytes.starts_with(b"VXC1") {
        VoxletWorldBundle::decode_vxc(bytes, &VoxletLimits::default())
            .map_err(|e| format!("failed to decode .vxc: {e}"))
    } else {
        compile_scene_file(path, &VoxletLimits::default()).map_err(|e| e.to_string())
    }
}

pub(crate) fn is_asset_pack_target(path: &Path) -> Result<bool, String> {
    if path.is_dir() {
        return Ok(path.join("pack.json").exists());
    }
    let bytes = fs::read(path).map_err(|e| format!("failed to read '{}': {e}", path.display()))?;
    if bytes.starts_with(&VXPACK_MAGIC) {
        return Ok(true);
    }
    if bytes.starts_with(b"VXC1") {
        return Ok(false);
    }
    let file_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or_default();
    if file_name == "pack.json" || file_name.ends_with(".pack.json") {
        return Ok(true);
    }
    if let Ok(val) = serde_json::from_slice::<serde_json::Value>(&bytes) {
        if val.get("world_ops").is_some() || val.get("environment").is_some() {
            return Ok(false);
        }
        if val.get("rigs").is_some() || val.get("bricks").is_some() {
            return Ok(true);
        }
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summary_never_offers_a_nonexistent_clip() {
        let recipe = serde_json::from_value(serde_json::json!({
            "id": "unit", "palette": {"x":"#112233"}, "frames": [["xx","xx"]]
        }))
        .unwrap();
        let (bytes, _) = voxlet_compiler::craft_pixel_grid_to_vxc(&recipe).unwrap();
        let mut bundle = VoxletWorldBundle::decode_vxc(&bytes, &VoxletLimits::default()).unwrap();
        let mut unrelated = bundle.rigs[0].clone();
        unrelated.id = "other".into();
        bundle.rigs[0].clips.clear();
        bundle.rigs.insert(0, unrelated);
        let report = bundle_summary_json(&bundle, None);
        assert!(report["actors"][0]["clips"].as_array().unwrap().is_empty());
        assert!(report["quick_embed"]["host_packet_example"].is_null());
    }

    #[test]
    fn every_registered_command_handles_help_flag_cleanly() {
        let help_args = vec!["--help".to_string()];
        for spec in COMMANDS {
            assert!(
                !spec.examples.is_empty(),
                "command '{}' should include at least one example",
                spec.name
            );
            assert!(
                dispatch(spec.name, &help_args).is_ok(),
                "command '{}' failed --help",
                spec.name
            );
        }
    }
}
