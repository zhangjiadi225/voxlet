//! Native media commands share the compiler's project, adapter and catalog APIs with MCP.
mod args;
mod export;
mod project;
pub(super) mod qa;
mod render;
mod session;

#[cfg(test)]
mod tests;

use args::range;
pub(super) use args::Options;
pub(super) use project::*;
pub(super) use session::Session;
use std::path::Path;
use voxlet_compiler::media::storage::read_json;
use voxlet_compiler::pipelines::video::*;

pub(super) type MediaResult<T> = Result<T, Box<dyn std::error::Error>>;

pub(super) const USAGE:&str="video open <video.mp4> --out <dir.vxvideo> [--id <name> --max-frames <N> --shot-threshold <value>]
  voxlet video review <dir.vxvideo> --out <sheet.png> [--shot <id> | --range <start:end>]
  voxlet video annotate <dir.vxvideo> --file <annotations.json>
  voxlet video extract <dir.vxvideo> [--shot <id> ... --adapter builtin-luma|builtin-box|<id> --adapter-bin <prog> --adapter-arg <arg> --targets <targets.json> --anchor centroid|bottom-center|top-left --pad <px>]
  voxlet video promote <dir.vxvideo> --library <dir.vxlib> (--slices <slices.json> | --all-tracks)
  voxlet video search <dir.vxlib> [--entity <id> --kind <kind> --tag <tag> --action <name> --json]
  voxlet video render <dir.vxvideo|dir.vxasset> --out <out.mp4|png-dir> [--start <N> --end <N> --hide-layer <id> --move-layer <id:dx:dy> --particle-layer <id> --particle-amount <value> --particle-effect burst|disturb|vortex|reform --particle-range <start:end> --particle-ramp <frames> --dense-particles --source-ref]";

pub fn run(args: &[String]) -> Result<(), String> {
    if matches!(args.first().map(String::as_str), Some("--help" | "-h")) {
        println!("voxlet {USAGE}");
        return Ok(());
    }
    dispatch(args).map_err(|e| e.to_string())
}

fn dispatch(args: &[String]) -> MediaResult<()> {
    let [cmd, input, rest @ ..] = args else {
        return Err(USAGE.into());
    };
    let path = Path::new(input);
    let mut opts = Options::parse(rest)?;
    match cmd.as_str() {
        "open" => {
            let out = opts.path("--out")?;
            let defaults = IngestOptions::default();
            let options = IngestOptions {
                id: opts.one("--id")?.map(String::from).unwrap_or(defaults.id),
                max_frames: opts.number("--max-frames")?,
                shot_threshold: opts
                    .number("--shot-threshold")?
                    .unwrap_or(defaults.shot_threshold),
            };
            opts.finish()?;
            let p = ingest_video_project(path, out, &options)?;
            println!(
                "{} frames, {} shots -> {}",
                p.frames.len(),
                p.shots.len(),
                out.display()
            );
        }
        "review" => {
            let out = opts.path("--out")?;
            let shot = opts.one("--shot")?;
            let frames = opts.one("--range")?.map(range).transpose()?;
            opts.finish()?;
            let sheet = review(path, out, shot, frames)?;
            println!("{} cells -> {}", sheet.cells.len(), out.display());
        }
        "annotate" => {
            let file = opts.path("--file")?;
            opts.finish()?;
            println!("revision {}", annotate(path, read_json(file)?, None)?);
        }
        "extract" => {
            let shots = opts.many("--shot");
            let id = opts.one("--adapter")?;
            let adapter: Box<dyn VideoAdapter + Send> =
                match opts.program(id.unwrap_or("external"))? {
                    Some(spec) => Box::new(spec),
                    None => registered_adapter(id.unwrap_or("builtin-luma"))?,
                };
            let options = ExtractOptions {
                targets: opts
                    .one("--targets")?
                    .map(|s| read_json(Path::new(s)))
                    .transpose()?
                    .unwrap_or_default(),
                anchor: anchor(opts.one("--anchor")?)?,
                pad_px: opts.number("--pad")?.unwrap_or(0),
                ..Default::default()
            };
            opts.finish()?;
            let _lock = project_lock(path)?;
            let p = extract_video_layers(path, &shots, adapter.as_ref(), &options)?;
            println!("{} tracks, revision {}", p.layers.len(), p.revision);
        }
        "promote" => {
            let library = opts.path("--library")?;
            let options = match (opts.one("--slices")?, opts.one("--all-tracks")?) {
                (Some(file), None) => read_json(Path::new(file))?,
                (None, Some(_)) => all_tracks(path)?,
                _ => return Err("choose --slices or --all-tracks".into()),
            };
            opts.finish()?;
            for dir in promote_assets_to_library(path, library, &options)? {
                println!("{}", dir.display());
            }
        }
        "search" => {
            let query = AssetQuery {
                entity_id: opts.one("--entity")?.map(String::from),
                kind: opts
                    .one("--kind")?
                    .map(|k| serde_json::from_value(k.replace('-', "_").into()))
                    .transpose()?,
                tags: opts.many("--tag"),
                action: opts.one("--action")?.map(String::from),
                ..Default::default()
            };
            let json = opts.one("--json")?.is_some();
            opts.finish()?;
            let assets = search_asset_library(path, &query)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&assets)?);
            } else {
                for asset in assets {
                    println!("{}\t{}\t{}", asset.id, asset.entity_id, asset.rel_path);
                }
            }
        }
        "render" => render::run(path, opts)?,
        other => return Err(format!("unknown video subcommand {other}").into()),
    }
    Ok(())
}
