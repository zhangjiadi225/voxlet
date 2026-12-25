use super::video::{MediaResult, Options};
use std::path::Path;
use voxlet_compiler::media::AnchorMode;
use voxlet_compiler::pipelines::{
    image::{dissect_hd_image, HdImageOptions},
    video::VideoAdapter,
};

pub fn run(args: &[String]) -> Result<(), String> {
    dissect(args).map_err(|e| e.to_string())
}

fn parse_anchor(s: &str) -> MediaResult<AnchorMode> {
    match s {
        "centroid" => Ok(AnchorMode::Centroid),
        "bottom-center" => Ok(AnchorMode::BottomCenter),
        "top-left" => Ok(AnchorMode::TopLeft),
        other => Err(format!("invalid --anchor {other:?}").into()),
    }
}

fn dissect(args: &[String]) -> MediaResult<()> {
    let [cmd, src, rest @ ..] = args else {
        return Err("usage: voxlet image dissect <image> --out <dir.vxasset> [--id <name> --entity <id> --tag <tag> --key-bg --bg-tolerance <N> --anchor centroid|bottom-center|top-left --adapter-bin <prog> --adapter-arg <arg> --pad <px>]".into());
    };
    if cmd != "dissect" {
        return Err(format!("unknown image subcommand {cmd}").into());
    }
    let mut opts = Options::parse(rest)?;
    let out = opts.path("--out")?;
    let adapter = opts.program("external")?;
    let key_bg = opts.one("--key-bg")?.is_some();
    let bg_tolerance = if let Some(tol) = opts.number::<f32>("--bg-tolerance")? {
        Some(tol)
    } else if key_bg {
        Some(38.0)
    } else {
        None
    };
    let anchor = opts
        .one("--anchor")?
        .map(parse_anchor)
        .transpose()?
        .unwrap_or_default();
    let options = HdImageOptions {
        id: opts.one("--id")?.unwrap_or("image").into(),
        entity_id: opts.one("--entity")?.map(String::from),
        tags: opts.many("--tag"),
        pad_px: opts.number("--pad")?.unwrap_or(0),
        anchor,
        adapter: adapter.as_ref().map(|a| a as &dyn VideoAdapter),
        bg_tolerance,
        ..Default::default()
    };
    opts.finish()?;
    let asset = dissect_hd_image(Path::new(src), out, &options)?;
    println!("{} -> {}", asset.id, out.display());
    Ok(())
}
