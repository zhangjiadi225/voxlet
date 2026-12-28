//! Only a local CLI invocation can select an executable. Model replies are data.
//! Never dispatch commands from a project, portable request or MCP edit.
use serde::Deserialize;
use serde_json::{json, Value};
use std::{collections::BTreeMap, path::Path, process::Command};
use voxlet_compiler::{media::storage, pipelines::image::LayerInput};

const PROTOCOL: &str = "voxlet.planes/1";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Masks {
    protocol: String,
    parts: Vec<Value>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Fills {
    protocol: String,
    fills: BTreeMap<String, String>,
}

fn invoke<T: serde::de::DeserializeOwned>(
    exe: &str,
    dir: &Path,
    stage: &str,
    request: Value,
) -> Result<T, String> {
    let input = dir.join(format!("{stage}.request.json"));
    let name = format!("{stage}.reply.json");
    let output = dir.join(&name);
    storage::write_json(&input, &request).map_err(|e| e.to_string())?;
    let status = Command::new(exe)
        .arg(input)
        .arg(&output)
        .stdout(std::process::Stdio::null())
        .status()
        .map_err(|e| format!("{stage}: {exe}: {e}"))?;
    if !status.success() {
        return Err(format!("{stage}: provider failed ({status})"));
    }
    let file = storage::local_path(dir, &name).map_err(|e| e.to_string())?;
    let meta = file
        .metadata()
        .map_err(|e| format!("{stage}: bad reply: {e}"))?;
    if !meta.is_file()
        || meta.len() > voxlet_format::VoxletLimits::default().max_uncompressed_bytes as u64
    {
        return Err(format!("{stage}: invalid model reply size or type"));
    }
    storage::read_json(&file).map_err(|e| format!("{stage}: bad reply: {e}"))
}

fn plane(dir: &Path, name: &str, size: [u32; 2]) -> Result<String, String> {
    let path = storage::local_path(dir, name).map_err(|e| e.to_string())?;
    if !path.is_file() {
        return Err(format!(
            "expected an output image inside the provider workspace: {name}"
        ));
    }
    let (w, h) = image::image_dimensions(&path).map_err(|e| e.to_string())?;
    if [w, h] != size {
        return Err(format!("{name}: expected canvas {size:?}, got {w}x{h}"));
    }
    path.into_os_string()
        .into_string()
        .map_err(|_| "plane path must be UTF-8".into())
}

pub(super) fn run(args: &[String]) -> Result<(), String> {
    let report = segment(args)?;
    println!(
        "{}",
        serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?
    );
    Ok(())
}

fn segment(args: &[String]) -> Result<Value, String> {
    let (source, args) = args.split_first().ok_or("expected an input image")?;
    let mut flags = BTreeMap::new();
    for pair in args.chunks(2) {
        let name = pair[0].as_str();
        if !matches!(
            name,
            "--id"
                | "--provider"
                | "--inpaint"
                | "--out"
                | "--options"
                | "--license"
                | "--max-vxc-bytes"
        ) {
            return Err(format!("unknown segment option: {name}"));
        }
        if flags
            .insert(
                name,
                pair.get(1)
                    .ok_or_else(|| format!("missing value for {name}"))?
                    .as_str(),
            )
            .is_some()
        {
            return Err(format!("duplicate option: {name}"));
        }
    }
    let required = |flag: &str| {
        flags
            .get(flag)
            .copied()
            .ok_or_else(|| format!("missing {flag}"))
    };
    let id = required("--id")?;
    let provider = required("--provider")?;
    let out = Path::new(required("--out")?);
    let limit = flags
        .get("--max-vxc-bytes")
        .map(|v| v.parse::<u64>())
        .transpose()
        .map_err(|e| e.to_string())?;
    let options = match flags.get("--options") {
        Some(file) => storage::read_json(Path::new(file)).map_err(|e| e.to_string())?,
        None => json!({}),
    };
    let scratch = storage::ScratchDir::new(&std::env::temp_dir()).map_err(|e| e.to_string())?;
    let dir = scratch.path().canonicalize().map_err(|e| e.to_string())?;
    // Both stages and the importer must see the same original pixels.
    let (w, h) = image::image_dimensions(source).map_err(|e| e.to_string())?;
    let size = LayerInput::Segments { parts: vec![] }.dimensions([w, h])?;
    let image = dir.join("source.png");
    storage::load_rgba8(Path::new(source))
        .map_err(|e| e.to_string())?
        .save(&image)
        .map_err(|e| e.to_string())?;
    let mut request = json!({"protocol":PROTOCOL,"stage":"segment","size":size,"source":"source.png","options":options});
    let Masks {
        protocol,
        mut parts,
    } = invoke(provider, &dir, "segment", request.clone())?;
    if protocol != PROTOCOL
        || parts.is_empty()
        || parts.len() > voxlet_format::VoxletLimits::default().max_surfels
    {
        return Err("invalid segment protocol or part count".into());
    }
    let mut ids = BTreeMap::new();
    for (i, part) in parts.iter().enumerate() {
        let name = part["id"].as_str().ok_or("missing part id")?;
        if ids.insert(name.to_owned(), i).is_some()
            || part.get("image").is_some()
            || part.get("fill").is_some()
        {
            return Err(format!("duplicate or reserved fields for {name}"));
        }
        let mut entry = part.clone();
        entry["image"] = json!("source.png");
        serde_json::from_value::<voxlet_compiler::pipelines::image::Segment>(entry)
            .map_err(|e| format!("invalid segment {name}: {e}"))?;
        plane(
            &dir,
            part["mask"]
                .as_str()
                .ok_or("expected a mask for each part")?,
            size,
        )?;
    }
    if let Some(inpaint) = flags.get("--inpaint") {
        request["stage"] = json!("inpaint");
        request["parts"] = json!(parts);
        let Fills { protocol, fills } = invoke(inpaint, &dir, "inpaint", request)?;
        if protocol != PROTOCOL {
            return Err("invalid inpaint protocol".into());
        }
        for (name, fill) in fills {
            let index = *ids
                .get(&name)
                .ok_or_else(|| format!("unknown fill part {name}"))?;
            parts[index]["fill"] = json!(plane(&dir, &fill, size)?);
        }
    }
    for part in &mut parts {
        part["image"] = json!(image);
        part["mask"] = json!(plane(
            &dir,
            part["mask"].as_str().ok_or("missing mask")?,
            size
        )?);
    }
    let mut result = super::split::create(
        out,
        json!({"mode":"split","entity_id":id,
        "license":flags.get("--license").copied().unwrap_or_default(),
        "input":{"kind":"segments","parts":parts},"max_vxc_bytes":limit}),
    )?;
    result["provider_protocol"] = json!(PROTOCOL);
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn model_planes_cannot_escape_or_resize_the_input() {
        let root = storage::ScratchDir::new(&std::env::temp_dir()).unwrap();
        let base = root.path();
        image::RgbaImage::new(2, 3)
            .save(base.join("mask.png"))
            .unwrap();
        assert!(plane(base, "../mask.png", [2, 3]).is_err());
        assert!(plane(base, "mask.png", [3, 2]).is_err());
        assert!(plane(base, "mask.png", [2, 3]).is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn invoke_two_stages_preserves_evidence_and_does_not_publish_on_failure() {
        use std::{fs, os::unix::fs::PermissionsExt};
        let root = storage::ScratchDir::new(&std::env::temp_dir()).unwrap();
        let path = |s: &str| root.path().join(s).to_str().unwrap().to_owned();
        let exe = path("model with spaces");
        let png = path("original.png");
        image::RgbaImage::from_pixel(2, 1, image::Rgba([255; 4]))
            .save(&png)
            .unwrap();
        let mut mask = image::RgbaImage::new(2, 1);
        mask.put_pixel(1, 0, image::Rgba([255; 4]));
        mask.save(path("mask.png")).unwrap();
        fs::write(&exe,r#"#!/bin/sh
set -eu
case "$1" in
 *segment.request.json)
   cp "$(dirname "$0")/mask.png" "$(dirname "$1")/"
   echo '{"protocol":"voxlet.planes/1","parts":[{"id":"road","role":"base","mask":"mask.png","pivot":[0,1]}]}' >"$2";;
 *inpaint.request.json)
   grep -q road "$1"
   cp "$(dirname "$1")/source.png" "$(dirname "$1")/back.png"
   echo '{"protocol":"voxlet.planes/1","fills":{"road":"back.png"}}' >"$2";;
 *) exit 1;;
esac
"#).unwrap();
        fs::set_permissions(&exe, fs::Permissions::from_mode(0o700)).unwrap();
        let mut args = vec![
            png,
            "--provider".into(),
            exe.clone(),
            "--inpaint".into(),
            exe.clone(),
            "--id".into(),
            "stage".into(),
            "--out".into(),
            path("project"),
        ];
        let report = segment(&args).unwrap();
        assert_eq!(
            report["source_point_counts"]["road"],
            json!({"ink":1,"inferred":1})
        );
        assert_eq!(report["visual_review"], true);
        args[8] = path("bad");
        args[4] = path("missing");
        assert!(segment(&args).is_err());
        assert!(!Path::new(&args[8]).exists());
    }
}
