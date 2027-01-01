//! Live interactive NDJSON session for deformable particle rigs (`voxlet rig-live`).

mod edit;
mod files;
mod render;
#[cfg(test)]
mod tests;

use std::fs;
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use image::{ImageFormat, RgbaImage};
use serde::de::DeserializeOwned;
use serde::Deserialize;
use serde_json::{json, Map, Value};
use voxlet_sim::particle_rig::{Actor, Driver, Element, Intent, ParticleKey, Rig, Values};

struct CliArgs {
    asset_path: PathBuf,
    out_dir: Option<PathBuf>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EmptyArgs {}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StepArgs {
    dt: f32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DirectArgs {
    #[serde(default)]
    controls: Values,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PaintArgs {
    key: ParticleKey,
    rgb: [u8; 3],
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectArgs {
    key: ParticleKey,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LocateArgs {
    xy: [u32; 2],
}

/// Minimal undo record captured only when a mutating request also triggers rendering.
enum Rollback {
    None,
    Controls {
        driver: Option<Box<Driver>>,
        controls: Values,
    },
    Paint {
        key: ParticleKey,
        rgb: [u8; 3],
    },
}

struct Session {
    rig: Arc<Rig>,
    actor: Actor,
    driver: Driver,
    out_dir: Option<PathBuf>,
    output: Option<render::Output>,
    #[cfg(test)]
    mock_render: Option<Result<Vec<u8>, String>>,
}

impl Session {
    fn new(rig: Arc<Rig>, out_dir: Option<PathBuf>) -> Self {
        let actor = Actor::new(Arc::clone(&rig));
        let driver = Driver::new(Arc::clone(&rig));
        Self {
            rig,
            actor,
            driver,
            out_dir,
            output: None,
            #[cfg(test)]
            mock_render: None,
        }
    }

    fn handle_line(&mut self, line: &str) -> Value {
        let raw = match serde_json::from_str::<Value>(line) {
            Ok(value) => value,
            Err(err) => return error_reply(format!("invalid json: {err}")),
        };
        match self.handle_request(raw) {
            Ok(reply) => reply,
            Err(err) => error_reply(err),
        }
    }

    fn handle_request(&mut self, raw: Value) -> Result<Value, String> {
        let mut map = match raw {
            Value::Object(map) => map,
            _ => return Err("request must be a JSON object".into()),
        };
        let op = match map.remove("op") {
            Some(Value::String(op)) => op,
            _ => return Err("missing or invalid 'op' field".into()),
        };
        let frame = match map.remove("frame") {
            None | Some(Value::Null) => None,
            Some(Value::String(name)) => {
                files::validate_frame_name(&name)?;
                if self.out_dir.is_none() {
                    return Err("frame output requires --out <dir>".into());
                }
                Some(name)
            }
            Some(_) => return Err("invalid 'frame' field: expected filename string".into()),
        };
        let draw = match map.remove("draw") {
            None | Some(Value::Null) => false,
            Some(Value::Bool(flag)) => flag,
            Some(_) => return Err("invalid 'draw' field: expected boolean".into()),
        };
        let needs_render = op == "render" || draw || frame.is_some();

        let (mut reply, rollback) = match op.as_str() {
            "pose" => {
                let intent: Intent = parse_payload(map, "pose")?;
                let rollback = if needs_render {
                    Rollback::Controls {
                        driver: Some(Box::new(self.driver.clone())),
                        controls: self.actor.controls().clone(),
                    }
                } else {
                    Rollback::None
                };
                let controls = self.driver.set(intent)?;
                if let Err(err) = self.actor.pose(&controls) {
                    self.apply_rollback(rollback);
                    return Err(err);
                }
                (base_reply(&self.actor), rollback)
            }
            "step" => {
                let args: StepArgs = parse_payload(map, "step")?;
                if !args.dt.is_finite() || args.dt < 0.0 {
                    return Err("invalid 'dt': expected non-negative finite number".into());
                }
                let rollback = if needs_render {
                    Rollback::Controls {
                        driver: Some(Box::new(self.driver.clone())),
                        controls: self.actor.controls().clone(),
                    }
                } else {
                    Rollback::None
                };
                let controls = self.driver.step(args.dt)?;
                if let Err(err) = self.actor.pose(&controls) {
                    self.apply_rollback(rollback);
                    return Err(err);
                }
                (base_reply(&self.actor), rollback)
            }
            "direct" => {
                let args: DirectArgs = parse_payload(map, "direct")?;
                let rollback = if needs_render {
                    Rollback::Controls {
                        driver: None,
                        controls: self.actor.controls().clone(),
                    }
                } else {
                    Rollback::None
                };
                self.actor.pose(&args.controls)?;
                (base_reply(&self.actor), rollback)
            }
            "paint" => {
                let args: PaintArgs = parse_payload(map, "paint")?;
                let old_rgb = if needs_render {
                    pixel_rgb(&self.actor, &args.key)
                } else {
                    None
                };
                self.actor.paint(&args.key, args.rgb)?;
                let rollback = match old_rgb {
                    Some(rgb) => Rollback::Paint { key: args.key, rgb },
                    None => Rollback::None,
                };
                (base_reply(&self.actor), rollback)
            }
            "project" => {
                let args: ProjectArgs = parse_payload(map, "project")?;
                let projection = self.actor.project(&args.key)?;
                let mut obj = base_reply(&self.actor);
                obj.insert(
                    "hit".into(),
                    serde_json::to_value(projection)
                        .map_err(|e| format!("failed serializing projection: {e}"))?,
                );
                (obj, Rollback::None)
            }
            "locate" => {
                let args: LocateArgs = parse_payload(map, "locate")?;
                let hit = self.actor.locate(args.xy)?;
                let mut obj = base_reply(&self.actor);
                obj.insert(
                    "hit".into(),
                    serde_json::to_value(hit)
                        .map_err(|e| format!("failed serializing hit: {e}"))?,
                );
                (obj, Rollback::None)
            }
            "describe" => {
                let _: EmptyArgs = parse_payload(map, "describe")?;
                let mut obj = base_reply(&self.actor);
                obj.insert("asset".into(), json!(self.rig.asset()));
                obj.insert("size".into(), json!(self.rig.size()));
                obj.insert("channels".into(), json!(self.rig.channels()));
                (obj, Rollback::None)
            }
            "reset" => {
                let _: EmptyArgs = parse_payload(map, "reset")?;
                let new_actor = Actor::new(Arc::clone(&self.rig));
                let new_driver = Driver::new(Arc::clone(&self.rig));
                let mut obj = base_reply(&new_actor);
                if needs_render {
                    // Render and save against the candidate reset actor before committing.
                    let (new_output, rgba, render_us) = self.render_fresh_actor(&new_actor)?;
                    if let Some(file_name) = frame.as_deref() {
                        self.save_frame(file_name, rgba)?;
                    }
                    self.actor = new_actor;
                    self.driver = new_driver;
                    self.output = new_output;
                    obj.insert("render_us".into(), json!(render_us));
                } else {
                    self.actor = new_actor;
                    self.driver = new_driver;
                    // Drop any cached GPU output bound to the previous actor instance.
                    self.output = None;
                }
                return Ok(Value::Object(obj));
            }
            "render" => {
                let _: EmptyArgs = parse_payload(map, "render")?;
                (base_reply(&self.actor), Rollback::None)
            }
            _ => return Err(format!("unknown op '{op}'")),
        };

        if needs_render {
            let render_result = self.render_rgba().and_then(|(rgba, render_us)| {
                if let Some(file_name) = frame.as_deref() {
                    self.save_frame(file_name, rgba)?;
                }
                Ok(render_us)
            });
            match render_result {
                Ok(render_us) => {
                    reply.insert("render_us".into(), json!(render_us));
                }
                Err(err) => {
                    self.apply_rollback(rollback);
                    return Err(err);
                }
            }
        }

        Ok(Value::Object(reply))
    }

    fn apply_rollback(&mut self, rollback: Rollback) {
        match rollback {
            Rollback::None => {}
            Rollback::Controls { driver, controls } => {
                if let Some(prev_driver) = driver {
                    self.driver = *prev_driver;
                }
                let _ = self.actor.pose(&controls);
            }
            Rollback::Paint { key, rgb } => {
                let _ = self.actor.paint(&key, rgb);
            }
        }
    }

    fn render_rgba(&mut self) -> Result<(Vec<u8>, u64), String> {
        #[cfg(test)]
        if let Some(mock) = &self.mock_render {
            return mock.clone().map(|rgba| (rgba, 0));
        }
        if self.output.is_none() {
            self.output = Some(render::Output::new(&self.actor)?);
        }
        let output = self
            .output
            .as_mut()
            .ok_or_else(|| "renderer unavailable".to_string())?;
        let started = Instant::now();
        let rgba = output.rgba(&self.actor)?;
        let render_us = u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX);
        Ok((rgba, render_us))
    }

    fn render_fresh_actor(
        &self,
        actor: &Actor,
    ) -> Result<(Option<render::Output>, Vec<u8>, u64), String> {
        #[cfg(test)]
        if let Some(mock) = &self.mock_render {
            return mock.clone().map(|rgba| (None, rgba, 0));
        }
        let mut output = render::Output::new(actor)?;
        let started = Instant::now();
        let rgba = output.rgba(actor)?;
        let render_us = u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX);
        Ok((Some(output), rgba, render_us))
    }

    fn save_frame(&self, file_name: &str, rgba: Vec<u8>) -> Result<(), String> {
        let out_dir = self
            .out_dir
            .as_ref()
            .ok_or_else(|| "frame output requires --out <dir>".to_string())?;
        let [width, height] = self.rig.size();
        let image = RgbaImage::from_raw(width, height, rgba).ok_or_else(|| {
            format!("rendered buffer size mismatch for {width}x{height} RGBA frame")
        })?;
        let mut png_bytes = Vec::new();
        image
            .write_to(&mut io::Cursor::new(&mut png_bytes), ImageFormat::Png)
            .map_err(|e| format!("failed encoding PNG frame '{file_name}': {e}"))?;
        fs::create_dir_all(out_dir).map_err(|e| {
            format!(
                "failed creating output directory '{}': {e}",
                out_dir.display()
            )
        })?;
        let dest = out_dir.join(file_name);
        files::write_regular_file_atomic(&dest, &png_bytes)
    }
}

/// Loads and decodes a `.vxrig` asset from disk while enforcing the CLI size cap.
pub(super) fn load(path: &Path) -> Result<Arc<Rig>, String> {
    let bytes = files::read_rig_file(path, files::MAX_RIG_FILE_BYTES)?;
    Ok(Arc::new(Rig::decode(&bytes)?))
}

/// Renders a `.vxrig` asset at rest on the GPU and writes `neutral.png` inside `out_dir`.
pub(super) fn render_neutral(path: &Path, out_dir: &Path) -> Result<(), String> {
    let rig = load(path)?;
    let mut session = Session::new(rig, Some(out_dir.to_path_buf()));
    let (rgba, _) = session.render_rgba()?;
    session.save_frame("neutral.png", rgba)
}

pub fn run(args: &[String]) -> Result<(), String> {
    let parsed = parse_args(args)?;
    let rig = load(&parsed.asset_path)?;
    let mut session = Session::new(rig, parsed.out_dir);

    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut out = stdout.lock();

    for line in stdin.lock().lines() {
        let line = line.map_err(|e| format!("failed reading stdin: {e}"))?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let reply = session.handle_line(trimmed);
        let encoded =
            serde_json::to_string(&reply).map_err(|e| format!("failed serializing reply: {e}"))?;
        writeln!(out, "{encoded}").map_err(|e| format!("failed writing stdout: {e}"))?;
        out.flush()
            .map_err(|e| format!("failed flushing stdout: {e}"))?;
    }
    Ok(())
}

/// Runs the interactive live particle rig editing session (`voxlet rig-edit`).
pub(super) fn run_edit(args: &[String]) -> Result<(), String> {
    edit::run(args)
}

/// Reads the current RGB of a pixel key for lightweight paint rollback.
fn pixel_rgb(actor: &Actor, key: &ParticleKey) -> Option<[u8; 3]> {
    let Element::Pixel { x, y } = key.element else {
        return None;
    };
    let [width, height] = actor.rig().size();
    if x >= width || y >= height {
        return None;
    }
    let idx = (y as usize)
        .checked_mul(width as usize)?
        .checked_add(x as usize)?
        .checked_mul(4)?;
    let rgba = actor.rgba();
    Some([*rgba.get(idx)?, *rgba.get(idx + 1)?, *rgba.get(idx + 2)?])
}

fn parse_args(args: &[String]) -> Result<CliArgs, String> {
    let mut asset_path: Option<PathBuf> = None;
    let mut out_dir: Option<PathBuf> = None;
    let mut i = 0;

    while i < args.len() {
        match args[i].as_str() {
            "--out" | "-o" => {
                if out_dir.is_some() {
                    return Err("duplicate --out argument".into());
                }
                i += 1;
                let value = args.get(i).ok_or("missing directory after --out")?;
                if value.is_empty() {
                    return Err("empty directory after --out".into());
                }
                out_dir = Some(PathBuf::from(value));
            }
            flag if flag.starts_with('-') => {
                return Err(format!("unknown flag '{flag}'"));
            }
            value => {
                if asset_path.is_some() {
                    return Err(format!("unexpected extra argument '{value}'"));
                }
                asset_path = Some(PathBuf::from(value));
            }
        }
        i += 1;
    }

    let asset_path = asset_path.ok_or("usage: voxlet rig-live <asset.vxrig> [--out <dir>]")?;
    Ok(CliArgs {
        asset_path,
        out_dir,
    })
}

fn parse_payload<T: DeserializeOwned>(map: Map<String, Value>, op: &str) -> Result<T, String> {
    serde_json::from_value(Value::Object(map)).map_err(|e| format!("invalid {op} request: {e}"))
}

fn base_reply(actor: &Actor) -> Map<String, Value> {
    let mut map = Map::new();
    map.insert("ok".into(), Value::Bool(true));
    map.insert("controls".into(), json!(actor.controls()));
    map
}

fn error_reply(message: String) -> Value {
    json!({
        "ok": false,
        "error": message,
    })
}
