//! Unified CLI Command Registry (`voxlet_cli::commands`).
//!
//! Single source of truth for command dispatch, `--help` usage generation, and shared bundle loaders.

mod bake_mesh;
mod batch;
mod bench;
mod build;
mod check;
mod craft_pixel;
mod dissect_layers;
mod dissect_sprite;
mod dissect_video;
mod entity;
mod image;
mod inspect;
mod mcp;
mod pack_build;
mod render_qa;
mod render_video;
mod video;

use std::fs;
use std::path::Path;

use voxlet_compiler::compile_scene_file;
use voxlet_format::{VoxletLimits, VoxletWorldBundle, VXPACK_MAGIC};

pub struct CommandSpec {
    pub name: &'static str,
    pub usage: &'static str,
    pub summary: &'static str,
    pub run: fn(&[String]) -> Result<(), String>,
}

/// Authoritative registry of all `voxlet` CLI subcommands.
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        name: "craft-pixel",
        usage: "craft-pixel <recipe.json> [--out-pack <dir> --out-scene <dir> --out-vxc <bundle.vxc> --id <name>]",
        summary: "Zero-image L0 compiler: craft animated sprites/props from declarative ASCII pixel grids",
        run: craft_pixel::run,
    },
    CommandSpec {
        name: "dissect-sprite",
        usage: "dissect-sprite <image|dir.vxasset | --action ... | --from-dir <dir>> --out-pack <dir> [--out-scene <dir> --id <name> --grid CxR|--auto-slice --clips idle:0-3,... --target-height 160 --world-height 28 --fps 6 --output-fps <F> --stride 1 --max-frames <N> --align auto|union|per-frame --bg-tolerance 38 --pixelize-mode contrast|lanczos|nearest|center --outline-expand 0.55 --palette-colors <K> --palette-ref <anchor.png|dir.vxasset> --indexed-delta --matting-cmd <cmd> --export-normal-map]",
        summary: "Dissect 2D spritesheets, .vxasset folders, or multi-state directories into RGBA8 / indexed-delta Asset Packs",
        run: dissect_sprite::run,
    },
    CommandSpec {
        name: "dissect-video",
        usage: "dissect-video <video.mp4|webm|gif | --action clip:video.mp4 ...> --out-pack <dir> [--out-scene <dir> --id <name> --fps 24 --max-frames 240 --auto-loop --min-loop-frames <N> --max-loop-frames <N> --target-height 160 --world-height 28 --pixelize-mode contrast --outline-expand 0.55 --palette-colors <K> --palette-ref <anchor.png|dir.vxasset> --bg-tolerance 38 --matting-cmd <cmd> --align auto|union|per-frame]",
        summary: "Extract high-FPS video/GIF frames via ffmpeg into 256-color indexed-delta StepHold Asset Packs (with optional --auto-loop)",
        run: dissect_video::run,
    },
    CommandSpec {
        name: "entity",
        usage: entity::USAGE,
        summary: "Manage & build canonical entity.json manifests unifying L0–L4 representations and @rep_key storyboards",
        run: entity::run,
    },
    CommandSpec {
        name: "dissect-layers",
        usage: "dissect-layers <--layer <name:path:y:z:h[:sway]> ... | --from-image <img.png> [--auto-layers 3 --depth-cmd <cmd>] | --stack-slices <a.png,b.png,...> [--slice-spacing 1.0 --world-width 20.0]> --out-pack <dir> --out-scene <dir> [--id <name> --bg-tolerance 38 --matting-cmd <cmd> --export-normal-map]",
        summary: "Dissect layered cutouts, depth maps, or sprite stacks into 2.5D animated scenes",
        run: dissect_layers::run,
    },
    CommandSpec {
        name: "bake-mesh",
        usage: "bake-mesh <model.glb|model.vrm|model.obj> --out-pack <pack.vxpack> [--out-scene <scene.vxc> --id <name> --resolution 320 --representation sparse-voxel|surfel --surfel-outline --max-surfels <N> --anim-mode auto|static|parts|frames --retarget-presets --retarget-clip <anim.glb> --attach-modular-sockets --auto-rig-cmd <cmd>]",
        summary: "Bake textured 3D meshes into 2-level sparse PBR micro-voxel shells or hollow 3D Surfel particle shells",
        run: bake_mesh::run,
    },
    CommandSpec {
        name: "pack-build",
        usage: "pack-build <pack.json | pack_dir> --out <pack.vxpack>",
        summary: "Validate and pack a reusable Asset Pack into LZ4 .vxpack",
        run: pack_build::run,
    },
    CommandSpec {
        name: "build",
        usage: "build <scene.json> --out <bundle.vxc>",
        summary: "Compile and validate a scene recipe into a compressed .vxc v2 bundle",
        run: build::run,
    },
    CommandSpec {
        name: "video",
        usage: video::USAGE,
        summary: "Review, extract, render and publish native-resolution video layers. Frame ranges are half-open.",
        run: video::run,
    },
    CommandSpec {
        name: "image",
        usage: "image dissect <image.png|jpg|webp> --out <dir.vxasset> [--id <name> --entity <id> --tag <tag> --key-bg --bg-tolerance <N> --anchor centroid|bottom-center|top-left --adapter-bin <prog> --adapter-arg <arg> --pad <px>]",
        summary: "Dissect an image into a native-resolution standalone asset",
        run: image::run,
    },
    CommandSpec {
        name: "check",
        usage: "check <pack.json | pack.vxpack | scene.json | bundle.vxc | .vxvideo | .vxasset | .vxlib> [--strict-spatial]",
        summary: "Validate pack/scene schema integrity, references, spatial QA, and VoxletLimits",
        run: check::run,
    },
    CommandSpec {
        name: "inspect",
        usage: "inspect <scene.json | bundle.vxc> [--json]",
        summary: "Export semantic 3D scene graph, spatial relations, issues, and camera framing report",
        run: inspect::run,
    },
    CommandSpec {
        name: "mcp",
        usage: "mcp",
        summary: "Run native stdio JSON-RPC 2.0 MCP server for AI Agent scene perception & rendering",
        run: mcp::run,
    },
    CommandSpec {
        name: "render-qa",
        usage: "render-qa <bundle.vxc | scene.json | .vxvideo | .vxasset> --out <dir> [--layer <subject>] [--width 1280 --height 640 --upscale 2 --preset <id> --clip <clip_id> --gif-frames 16 --seek-ms 2200 --tour --diag-views --sprite-qa]",
        summary: "Render headless GPU QA stills, 4-panel sheet, 6-view diagnostics, sprite QA JSON/filmstrip & living GIF",
        run: render_qa::run,
    },
    CommandSpec {
        name: "render-video",
        usage: "render-video <bundle.vxc | scene.json> --out <path> [--storyboard <sb.json> --fps 30 --duration-ms 4000 --aspect 16:9|9:16|1:1 --upscale 2 --transparent --format mp4|webm|mov|gif|webp|png-seq]",
        summary: "Deterministically render HD animated videos or storyboards via headless GPU",
        run: render_video::run,
    },
    CommandSpec {
        name: "bench",
        usage: "bench <bundle.vxc | scene.json> [--actors 820 --frames 180 --width 1920 --height 1080 --upscale 2 --surfel-compute --surfel-lod-bias 1.0 --surfel-outline]",
        summary: "Run strict synchronous GPU frame-time benchmarking (Maintain::Wait)",
        run: bench::run,
    },
    CommandSpec {
        name: "batch",
        usage: "batch <manifest.json> --out <dir> [--jobs <N>] [--render-qa] [--qa-size 360] [--bench-frames 60] [--upscale 1]",
        summary: "Run multi-core heterogeneous asset factory via PipelineRegistry",
        run: batch::run,
    },
];

pub fn print_usage() {
    eprintln!(
        "Voxlet CLI v{} — Domain-Agnostic Rust + wgpu Hybrid Pixel Engine Toolchain\n\nCommands:",
        env!("CARGO_PKG_VERSION")
    );
    for cmd in COMMANDS {
        eprintln!("  voxlet {}\n      {}", cmd.usage, cmd.summary);
    }
}

pub fn dispatch(name: &str, args: &[String]) -> Result<(), String> {
    let spec = COMMANDS
        .iter()
        .find(|c| c.name == name)
        .ok_or_else(|| format!("unknown command '{name}' (run 'voxlet --help' for usage)"))?;
    (spec.run)(args)
}

pub(crate) fn load_or_compile_world(path_str: &str) -> Result<VoxletWorldBundle, String> {
    let path = Path::new(path_str);
    let bytes = fs::read(path).map_err(|e| format!("failed to read '{}': {e}", path.display()))?;
    if bytes.starts_with(b"VXC1") {
        VoxletWorldBundle::decode_vxc(&bytes, &VoxletLimits::default())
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
