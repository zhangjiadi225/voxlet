use super::video::{MediaResult, Options};
use std::path::Path;
use voxlet_compiler::pipelines::{
    image::{dissect_hd_image, HdImageOptions},
    video::VideoAdapter,
};

pub fn run(args: &[String]) -> Result<(), String> {
    dissect(args).map_err(|e| e.to_string())
}

fn dissect(args: &[String]) -> MediaResult<()> {
    let [cmd, src, rest @ ..] = args else {
        return Err("usage: voxlet image dissect <image> --out <dir.vxasset>".into());
    };
    if cmd != "dissect" {
        return Err(format!("unknown image subcommand {cmd}").into());
    }
    let mut opts = Options::parse(rest)?;
    let out = opts.path("--out")?;
    let adapter = opts.program("external")?;
    let options = HdImageOptions {
        id: opts.one("--id")?.unwrap_or("image").into(),
        entity_id: opts.one("--entity")?.map(String::from),
        tags: opts.many("--tag"),
        pad_px: opts.number("--pad")?.unwrap_or(0),
        adapter: adapter.as_ref().map(|a| a as &dyn VideoAdapter),
        ..Default::default()
    };
    opts.finish()?;
    let asset = dissect_hd_image(Path::new(src), out, &options)?;
    println!("{} -> {}", asset.id, out.display());
    Ok(())
}
