//! Only a local CLI invocation can select an executable. Model replies are data.
//! Never dispatch commands from a project, portable request or MCP edit.
use serde::Deserialize;
use serde_json::{json, Value};
use std::{collections::BTreeMap, path::Path, process::Command};
use voxlet_compiler::{media::storage, pipelines::image::LayerInput};

mod targets;
#[cfg(test)]
mod tests;

const PROTOCOL: &str = "voxlet.planes/1";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Masks {
    protocol: String,
    parts: Vec<Value>,
    targets: Option<BTreeMap<String, String>>,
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
                | "--parts"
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
    let manual = flags.get("--parts");
    if manual.is_some() == flags.contains_key("--provider") {
        return Err("specify exactly one of --provider or --parts".into());
    }
    if manual.is_some() {
        required("--inpaint")?;
    }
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
    let (w, h) = image::image_dimensions(source).map_err(|e| e.to_string())?;
    let size = LayerInput::Segments { parts: vec![] }.dimensions([w, h])?;
    let original = storage::load_rgba8(Path::new(source)).map_err(|e| e.to_string())?;
    let mut request = json!({"protocol":PROTOCOL,"stage":"segment","size":size,"source":"source.png","options":options});
    let Masks {
        protocol,
        mut parts,
        mut targets,
    } = if let Some(path) = manual {
        storage::read_json(Path::new(path)).map_err(|e| e.to_string())?
    } else {
        storage::save_rgba8(&dir.join("source.png"), &original).map_err(|e| e.to_string())?;
        let reply = invoke(required("--provider")?, &dir, "segment", request.clone())?;
        let staged_source = plane(&dir, "source.png", size)?;
        if storage::load_rgba8(Path::new(&staged_source)).map_err(|e| e.to_string())? != original {
            return Err("segment: provider modified source.png".into());
        }
        reply
    };
    if protocol != PROTOCOL
        || parts.is_empty()
        || parts.len() > voxlet_format::VoxletLimits::default().max_surfels
    {
        return Err("invalid segment protocol or part count".into());
    }
    if manual.is_some() && targets.is_none() {
        return Err("--parts requires explicit inpainting targets".into());
    }
    let mut ids = BTreeMap::new();
    for (i, part) in parts.iter().enumerate() {
        let name = part["id"].as_str().ok_or("missing part id")?;
        if name.trim().is_empty() {
            return Err("empty part id".into());
        }
        if ids.insert(name.to_owned(), i).is_some()
            || (manual.is_none() && part.get("image").is_some())
            || part.get("fill").is_some()
        {
            return Err(format!("duplicate or reserved fields for {name}"));
        }
        if manual.is_none() && !part["mask"].is_string() {
            return Err(format!("{name}: expected a segmentation mask"));
        }
    }

    // A clean workspace prevents provider filenames from colliding with
    // generated masks. Never hand the inpainting process the originals.
    let prepared;
    let inputs = if let Some(regions) = &mut targets {
        let base = manual
            .and_then(|file| Path::new(file).parent())
            .unwrap_or(&dir);
        prepared = storage::ScratchDir::new(&std::env::temp_dir()).map_err(|e| e.to_string())?;
        let inputs = prepared.path();
        storage::save_rgba8(&inputs.join("source.png"), &original).map_err(|e| e.to_string())?;
        targets::prepare(base, inputs, &original, &mut parts, regions)?;
        request["targets"] = json!(regions);
        inputs
    } else {
        for part in &parts {
            let mut entry = part.clone();
            entry["image"] = json!("source.png");
            serde_json::from_value::<voxlet_compiler::pipelines::image::Segment>(entry)
                .map_err(|e| format!("invalid segment: {e}"))?;
            plane(&dir, part["mask"].as_str().unwrap(), size)?;
        }
        // Older two-stage providers can reuse intermediate files in their
        // original workspace. Snapshot the inputs before the second call.
        if flags.contains_key("--inpaint") {
            prepared =
                storage::ScratchDir::new(&std::env::temp_dir()).map_err(|e| e.to_string())?;
            copy_inputs(&dir, prepared.path(), &parts, None)?;
            prepared.path()
        } else {
            dir.as_path()
        }
    };
    let mut counts = BTreeMap::new();
    let inpaint_work;
    if let Some(inpaint) = flags.get("--inpaint") {
        let work = if targets.is_some() {
            inpaint_work =
                storage::ScratchDir::new(&std::env::temp_dir()).map_err(|e| e.to_string())?;
            let work = inpaint_work
                .path()
                .canonicalize()
                .map_err(|e| e.to_string())?;
            copy_inputs(inputs, &work, &parts, targets.as_ref())?;
            work
        } else {
            dir.clone()
        };
        request["stage"] = json!("inpaint");
        request["parts"] = json!(parts);
        let Fills { protocol, fills } = invoke(inpaint, &work, "inpaint", request)?;
        if protocol != PROTOCOL {
            return Err("invalid inpaint protocol".into());
        }
        for (name, fill) in fills {
            let index = *ids
                .get(&name)
                .ok_or_else(|| format!("unknown fill part {name}"))?;
            let path = plane(&work, &fill, size)?;
            if let Some(regions) = &targets {
                let mask = regions
                    .get(&name)
                    .ok_or_else(|| format!("{name}: unrequested fill"))?;
                let output = inputs.join(format!("fill-{index}.png"));
                let evidence = targets::restrict(&inputs.join(mask), Path::new(&path), &output)
                    .map_err(|e| format!("{name}: {e}"))?;
                counts.insert(name, evidence);
                parts[index]["fill"] = json!(output);
            } else {
                parts[index]["fill"] = json!(path);
            }
        }
        if let Some(regions) = &targets {
            for name in regions.keys() {
                if !counts.contains_key(name) {
                    return Err(format!("{name}: missing requested fill"));
                }
            }
        }
    }
    for part in &mut parts {
        let name = part["image"].as_str().unwrap_or("source.png");
        part["image"] = json!(plane(inputs, name, size)?);
        let mask = part["mask"].as_str().ok_or("missing prepared mask")?;
        part["mask"] = json!(plane(inputs, mask, size)?);
    }
    let mut result = super::split::create(
        out,
        json!({"mode":"split","entity_id":id,
        "license":flags.get("--license").copied().unwrap_or_default(),
        "input":{"kind":"segments","parts":parts},"max_vxc_bytes":limit}),
    )?;
    result["provider_protocol"] = json!(PROTOCOL);
    if !counts.is_empty() {
        result["inpaint_counts"] = json!(counts);
    }
    Ok(result)
}

fn copy_inputs(
    source: &Path,
    work: &Path,
    parts: &[Value],
    targets: Option<&BTreeMap<String, String>>,
) -> Result<(), String> {
    let images = parts
        .iter()
        .flat_map(|p| [p["mask"].as_str(), p["image"].as_str()])
        .flatten();
    let masks = targets
        .into_iter()
        .flat_map(|t| t.values().map(String::as_str));
    for name in std::iter::once("source.png").chain(images).chain(masks) {
        let dest = storage::local_path(work, name).map_err(|e| e.to_string())?;
        if !dest.exists() {
            std::fs::create_dir_all(dest.parent().unwrap()).map_err(|e| e.to_string())?;
            std::fs::copy(source.join(name), dest).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}
