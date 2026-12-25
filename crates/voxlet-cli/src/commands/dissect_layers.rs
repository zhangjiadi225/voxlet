use std::path::PathBuf;

use voxlet_compiler::{dissect_layers_to_pack, LayerSpec};

pub fn run(args: &[String]) -> Result<(), String> {
    let mut id = "layered".to_string();
    let mut out_pack: Option<PathBuf> = None;
    let mut out_scene: Option<PathBuf> = None;
    let mut bg_tolerance: f32 = 38.0;
    let mut layers: Vec<LayerSpec> = Vec::new();

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--id" => {
                i += 1;
                id = args.get(i).ok_or("missing --id")?.to_string();
            }
            "--out-pack" => {
                i += 1;
                out_pack = Some(PathBuf::from(args.get(i).ok_or("missing --out-pack")?));
            }
            "--out-scene" => {
                i += 1;
                out_scene = Some(PathBuf::from(args.get(i).ok_or("missing --out-scene")?));
            }
            "--bg-tolerance" => {
                i += 1;
                bg_tolerance = args
                    .get(i)
                    .ok_or("missing --bg-tolerance")?
                    .parse()
                    .map_err(|_| "invalid --bg-tolerance")?;
            }
            "--layer" => {
                i += 1;
                let spec = args
                    .get(i)
                    .ok_or("missing --layer name:path:y:z:h[:sway]")?;
                let parts: Vec<&str> = spec.split(':').collect();
                if parts.len() < 5 {
                    return Err(format!(
                        "invalid --layer '{spec}', expected name:path:y:z:h[:sway]"
                    ));
                }
                layers.push(LayerSpec {
                    name: parts[0].into(),
                    image_path: parts[1].into(),
                    y_depth: parts[2].parse().map_err(|_| "invalid layer y")?,
                    z_base: parts[3].parse().map_err(|_| "invalid layer z")?,
                    height_voxels: parts[4].parse().map_err(|_| "invalid layer height")?,
                    roll_sway_rad: parts
                        .get(5)
                        .and_then(|s| s.parse().ok())
                        .unwrap_or(0.0),
                });
            }
            other => return Err(format!("unknown option '{other}'")),
        }
        i += 1;
    }

    let pack_dir = out_pack.ok_or("--out-pack <dir> is required")?;
    let scene_dir = out_scene.ok_or("--out-scene <dir> is required")?;
    if layers.is_empty() {
        return Err("at least one --layer is required".into());
    }
    dissect_layers_to_pack(&id, &layers, &pack_dir, &scene_dir, bg_tolerance)
        .map_err(|e| e.to_string())?;
    println!(
        "Dissected {} 2.5D true-color layers -> {} & {}",
        layers.len(),
        pack_dir.display(),
        scene_dir.display()
    );
    Ok(())
}

