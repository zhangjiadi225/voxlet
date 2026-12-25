use std::path::PathBuf;
use std::time::Instant;

use voxlet_compiler::{
    dissect_actions_to_pack, dissect_dir_to_pack, dissect_spritesheet_to_pack, parse_align_mode,
    parse_clip_specs, DissectActionsOptions, DissectSpriteOptions, SpriteActionInput,
    SpriteAlignMode,
};

fn parse_action_spec(spec: &str) -> Result<SpriteActionInput, String> {
    let (clip_id, rest) = spec
        .split_once(':')
        .ok_or_else(|| format!("invalid --action '{spec}', expected clip_id:src1[,src2...][:manifest.json]"))?;
    let clip_id = clip_id.trim();
    if clip_id.is_empty() {
        return Err(format!("empty clip_id in --action '{spec}'"));
    }
    let (sources_part, manifest_path) = if let Some((left, right)) = rest.rsplit_once(':') {
        if right.trim().to_ascii_lowercase().ends_with(".json") && !left.is_empty() {
            (left, Some(PathBuf::from(right.trim())))
        } else {
            (rest, None)
        }
    } else {
        (rest, None)
    };
    let sources: Vec<PathBuf> = sources_part
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .collect();
    if sources.is_empty() {
        return Err(format!("no source images in --action '{spec}'"));
    }
    Ok(SpriteActionInput {
        clip_id: clip_id.to_string(),
        sources,
        manifest_path,
        grid: None,
        fps: None,
    })
}

pub fn run(args: &[String]) -> Result<(), String> {
    let mut image_path: Option<PathBuf> = None;
    let mut from_dir: Option<PathBuf> = None;
    let mut states_str: Option<String> = None;
    let mut actions: Vec<SpriteActionInput> = Vec::new();
    let mut manifest_path: Option<PathBuf> = None;
    let mut out_pack: Option<PathBuf> = None;
    let mut out_scene: Option<PathBuf> = None;
    let mut id: String = "sprite".into();
    let mut grid: Option<(u32, u32)> = None;
    let mut auto_slice = false;
    let mut target_height: u32 = 128;
    let mut world_height_voxels: f32 = 24.0;
    let mut clips_str: Option<String> = None;
    let mut fps: f32 = 6.0;
    let mut stride: usize = 1;
    let mut max_frames: Option<usize> = None;
    let mut align: SpriteAlignMode = SpriteAlignMode::Auto;
    let mut bg_tolerance: f32 = 38.0;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--out-pack" => {
                i += 1;
                out_pack = Some(PathBuf::from(args.get(i).ok_or("missing --out-pack dir")?));
            }
            "--out-scene" => {
                i += 1;
                out_scene = Some(PathBuf::from(args.get(i).ok_or("missing --out-scene dir")?));
            }
            "--id" => {
                i += 1;
                id = args.get(i).ok_or("missing --id")?.to_string();
            }
            "--action" => {
                i += 1;
                let spec = args
                    .get(i)
                    .ok_or("missing --action clip_id:src1[,src2...][:manifest.json]")?;
                actions.push(parse_action_spec(spec)?);
            }
            "--from-dir" => {
                i += 1;
                from_dir = Some(PathBuf::from(args.get(i).ok_or("missing --from-dir <dir>")?));
            }
            "--states" => {
                i += 1;
                states_str = Some(args.get(i).ok_or("missing --states s1,s2,...")?.to_string());
            }
            "--manifest" => {
                i += 1;
                manifest_path = Some(PathBuf::from(
                    args.get(i).ok_or("missing --manifest <meta.json>")?,
                ));
            }
            "--grid" => {
                i += 1;
                let g = args.get(i).ok_or("missing --grid CxR")?;
                let (cs, rs) = g
                    .split_once('x')
                    .or_else(|| g.split_once('X'))
                    .ok_or("invalid --grid, expected CxR (e.g. 4x4)")?;
                let cols: u32 = cs.parse().map_err(|_| "invalid grid cols")?;
                let rows: u32 = rs.parse().map_err(|_| "invalid grid rows")?;
                grid = Some((cols, rows));
            }
            "--auto-slice" => {
                auto_slice = true;
            }
            "--target-height" => {
                i += 1;
                target_height = args
                    .get(i)
                    .ok_or("missing --target-height")?
                    .parse()
                    .map_err(|_| "invalid --target-height")?;
            }
            "--world-height" => {
                i += 1;
                world_height_voxels = args
                    .get(i)
                    .ok_or("missing --world-height")?
                    .parse()
                    .map_err(|_| "invalid --world-height")?;
            }
            "--clips" => {
                i += 1;
                clips_str = Some(args.get(i).ok_or("missing --clips")?.to_string());
            }
            "--fps" => {
                i += 1;
                fps = args
                    .get(i)
                    .ok_or("missing --fps")?
                    .parse()
                    .map_err(|_| "invalid --fps")?;
            }
            "--stride" => {
                i += 1;
                stride = args
                    .get(i)
                    .ok_or("missing --stride")?
                    .parse()
                    .map_err(|_| "invalid --stride")?;
            }
            "--max-frames" => {
                i += 1;
                max_frames = Some(
                    args.get(i)
                        .ok_or("missing --max-frames")?
                        .parse()
                        .map_err(|_| "invalid --max-frames")?,
                );
            }
            "--align" => {
                i += 1;
                align = parse_align_mode(args.get(i).ok_or("missing --align")?)?;
            }
            "--bg-tolerance" => {
                i += 1;
                bg_tolerance = args
                    .get(i)
                    .ok_or("missing --bg-tolerance")?
                    .parse()
                    .map_err(|_| "invalid --bg-tolerance")?;
            }
            other if !other.starts_with('-') => {
                image_path = Some(PathBuf::from(other));
            }
            other => return Err(format!("unknown option '{other}'")),
        }
        i += 1;
    }

    let pack_dir = out_pack.ok_or("--out-pack <dir> is required")?;
    let t0 = Instant::now();

    let rep = if !actions.is_empty() {
        dissect_actions_to_pack(
            &pack_dir,
            out_scene.as_deref(),
            &DissectActionsOptions {
                id: id.clone(),
                actions,
                target_height,
                world_height_voxels,
                default_fps: fps,
                output_fps: None,
                max_frames_per_action: max_frames,
                stride,
                bg_tolerance,
                align,
            },
        )
        .map_err(|e| e.to_string())?
    } else if let Some(dir) = from_dir {
        let states_filter: Option<Vec<String>> = states_str.map(|s| {
            s.split(',')
                .map(|x| x.trim().to_string())
                .filter(|x| !x.is_empty())
                .collect()
        });
        dissect_dir_to_pack(
            &dir,
            states_filter.as_deref(),
            &pack_dir,
            out_scene.as_deref(),
            &DissectSpriteOptions {
                id: id.clone(),
                target_height,
                world_height_voxels,
                fps,
                bg_tolerance,
                align,
                ..DissectSpriteOptions::default()
            },
        )
        .map_err(|e| e.to_string())?
    } else {
        let img = image_path.ok_or("missing <image> path (or --action / --from-dir)")?;
        let clips = if let Some(cs) = clips_str {
            parse_clip_specs(&cs)?
        } else {
            Vec::new()
        };
        dissect_spritesheet_to_pack(
            &img,
            &pack_dir,
            out_scene.as_deref(),
            &DissectSpriteOptions {
                id: id.clone(),
                grid,
                auto_slice,
                target_height,
                clips,
                fps,
                bg_tolerance,
                world_height_voxels,
                max_frames_per_action: max_frames,
                stride,
                align,
                manifest_path,
            },
        )
        .map_err(|e| e.to_string())?
    };

    println!(
        "Dissected '{id}' spritesheet -> {} in {:.1} ms\n  frames: {} ({}x{} RGBA8 lossless), bg_key: {:?}, clips: [{}]",
        pack_dir.display(),
        t0.elapsed().as_secs_f64() * 1000.0,
        rep.frame_count,
        rep.frame_size[0],
        rep.frame_size[1],
        rep.detected_bg_rgb,
        rep.clip_ids.join(", ")
    );
    Ok(())
}

