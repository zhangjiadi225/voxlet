use std::path::PathBuf;
use std::time::Instant;

use voxlet_compiler::bake_mesh_file_to_outputs;

pub fn run(args: &[String]) -> Result<(), String> {
    let mut mesh_path: Option<PathBuf> = None;
    let mut out_pack: Option<PathBuf> = None;
    let mut out_scene: Option<PathBuf> = None;
    let mut id = "baked_mesh".to_string();
    let mut resolution: u16 = 128;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--out-pack" | "-o" => {
                i += 1;
                out_pack = Some(PathBuf::from(
                    args.get(i).ok_or("missing --out-pack <pack.vxpack>")?,
                ));
            }
            "--out-scene" => {
                i += 1;
                out_scene = Some(PathBuf::from(
                    args.get(i).ok_or("missing --out-scene <scene.vxc>")?,
                ));
            }
            "--id" => {
                i += 1;
                id = args.get(i).ok_or("missing --id")?.to_string();
            }
            "--resolution" | "--res" => {
                i += 1;
                resolution = args
                    .get(i)
                    .ok_or("missing --resolution")?
                    .parse()
                    .map_err(|_| "invalid --resolution")?;
            }
            other if !other.starts_with('-') => {
                mesh_path = Some(PathBuf::from(other));
            }
            other => return Err(format!("unknown option '{other}'")),
        }
        i += 1;
    }

    let mp = mesh_path.ok_or("missing <model.glb|model.obj>")?;
    let op = out_pack.ok_or("--out-pack <pack.vxpack> is required")?;
    let t0 = Instant::now();
    let rep = bake_mesh_file_to_outputs(&mp, &op, out_scene.as_deref(), &id, resolution)
        .map_err(|e| e.to_string())?;

    println!(
        "Baked sparse surface '{}' -> {} in {:.1} ms\n  dims: {:?}, macro grid: {:?}, occupied 8^3 blocks: {}/{} ({:.1}%), active surface voxels: {}",
        id,
        op.display(),
        t0.elapsed().as_secs_f64() * 1000.0,
        rep.brick_dims,
        rep.macro_grid_dims,
        rep.occupied_blocks,
        rep.total_blocks,
        rep.occupancy_ratio * 100.0,
        rep.active_voxels
    );
    Ok(())
}

