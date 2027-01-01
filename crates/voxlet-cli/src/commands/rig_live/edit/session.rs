//! Stateful interactive editing session coordinator for `voxlet rig-edit`.

use std::collections::{BTreeMap, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;

use serde_json::Value;
use voxlet_sim::particle_rig::editing::{check_key, part_keys, pick, upsert, Editor, History};
use voxlet_sim::particle_rig::{Driver, ParticleKey, Rig, Values};

use super::output::Output;
use super::protocol::{parse, Request};
use super::{project, reply};

/// Maximum number of recent rendered frame snapshots retained for frame-matched picking.
const MAX_FRAME_SNAPSHOTS: usize = 4;

/// Lightweight snapshot of the rendered state associated with a committed output frame.
struct FrameSnapshot {
    id: u64,
    base: u64,
    time: f64,
    controls: Values,
}

/// Minimal rollback record for a single history-mutating edit (`apply`, `remove`, `clear`).
struct HistoryRollback {
    history: History,
    selection: Option<ParticleKey>,
    base: u64,
}

/// Full transactional snapshot used only when loading a saved project file.
struct FullRollback {
    history: History,
    driver: Driver,
    controls: Values,
    time: f64,
    selection: Option<ParticleKey>,
    base: u64,
}

/// Lightweight per-request rollback token capturing only the mutable subset touched by an op.
enum Rollback {
    None,
    Selection(Option<ParticleKey>),
    Pose {
        driver: Box<Driver>,
        controls: Values,
        time: f64,
    },
    Time {
        controls: Values,
        time: f64,
    },
    History(Box<HistoryRollback>),
    Undo {
        base: u64,
    },
    Redo {
        base: u64,
    },
    Full(Box<FullRollback>),
}

/// Interactive native particle editing session coordinating editor state, pose driver,
/// undo/redo history, project persistence, and lazy GPU frame output.
pub(super) struct Session {
    pub(super) rig: Arc<Rig>,
    pub(super) editor: Editor,
    pub(super) driver: Driver,
    pub(super) history: History,
    pub(super) selection: Option<ParticleKey>,
    pub(super) base: u64,
    render_id: u64,
    frames: VecDeque<FrameSnapshot>,
    pub(super) dir: PathBuf,
    pub(super) digest: String,
    pub(super) output: Output,
    pub(super) parts: BTreeMap<String, ParticleKey>,
}

impl Session {
    /// Creates a new editing session anchored to `rig` and output directory `dir`.
    pub(super) fn new(rig: Arc<Rig>, dir: PathBuf, digest: String) -> Self {
        let parts = part_keys(&rig);
        let editor = Editor::new(Arc::clone(&rig));
        let driver = Driver::new(Arc::clone(&rig));
        Self {
            rig,
            editor,
            driver,
            history: History::new(),
            selection: None,
            base: 0,
            render_id: 0,
            frames: VecDeque::with_capacity(MAX_FRAME_SNAPSHOTS),
            dir,
            digest,
            output: Output::default(),
            parts,
        }
    }

    /// Parses and executes a single NDJSON request with transactional rollback on failure.
    pub(super) fn handle(&mut self, request: Value) -> Result<Value, String> {
        let (req, frame) = parse(request)?;

        if let Some(expected_base) = req.base() {
            if expected_base != self.base {
                return Err(format!(
                    "stale base revision: expected {expected_base}, current {}",
                    self.base
                ));
            }
        }

        let rollback = match &req {
            Request::Describe
            | Request::State
            | Request::Locate { .. }
            | Request::Project { .. } => Rollback::None,

            Request::Render => {
                if frame.is_none() {
                    return Err("render request requires 'frame'".into());
                }
                Rollback::None
            }

            Request::Select { key } => {
                check_key(self.editor.actor().rig(), key)?;
                let prev_selection = self.selection.replace(key.clone());
                Rollback::Selection(prev_selection)
            }

            Request::Pick { xy } => {
                let key = pick(self.editor.actor(), *xy)?;
                let prev_selection = self.selection.replace(key);
                Rollback::Selection(prev_selection)
            }

            Request::PickFrame { xy, render_id } => {
                let key = self.pick_from_frame(*xy, *render_id)?;
                let prev_selection = self.selection.replace(key);
                Rollback::Selection(prev_selection)
            }

            Request::Pose { intent } => {
                let time = self.editor.time();
                self.apply_driver_update(time, |driver| driver.set(intent.clone()))?
            }

            Request::Adjust { wind, blink } => {
                let time = self.editor.time();
                self.apply_driver_update(time, |driver| {
                    if let Some(wind) = *wind {
                        driver.set_wind(wind)?;
                    }
                    if let Some(blink) = *blink {
                        driver.set_blink(blink)?;
                    }
                    Ok(driver.values())
                })?
            }

            Request::Step { dt } => {
                if !dt.is_finite() || *dt <= 0.0 {
                    return Err(format!("invalid dt: expected finite value > 0, got {dt}"));
                }
                let next_time = self.editor.time() + f64::from(*dt);
                if !next_time.is_finite() || !(0.0..=1e9).contains(&next_time) {
                    return Err(format!(
                        "step advances time out of range [0, 1e9]: {next_time}"
                    ));
                }
                self.apply_driver_update(next_time, |driver| driver.step(*dt))?
            }

            Request::Seek { time } => {
                let prev_time = self.editor.time();
                let controls = self.editor.actor().controls().clone();
                self.editor.evaluate(&controls, *time)?;
                Rollback::Time {
                    controls,
                    time: prev_time,
                }
            }

            Request::Apply { layers, .. } => {
                let next_base = self.next_base()?;
                let next_layers = upsert(
                    self.editor.actor().rig(),
                    self.history.layers(),
                    layers.clone(),
                )?;
                let next_selection = layers.last().map(|layer| layer.key.clone());
                let prev_history = self.history.clone();
                let prev_selection = self.selection.clone();
                let prev_base = self.base;

                self.editor.set_layers(next_layers.clone())?;
                if let Err(err) = self.history.commit(self.editor.actor().rig(), next_layers) {
                    let _ = self.editor.set_layers(prev_history.layers().to_vec());
                    return Err(err);
                }
                self.selection = next_selection;
                self.base = next_base;

                Rollback::History(Box::new(HistoryRollback {
                    history: prev_history,
                    selection: prev_selection,
                    base: prev_base,
                }))
            }

            Request::Remove { key, .. } => {
                let next_base = self.next_base()?;
                let Some(pos) = self
                    .history
                    .layers()
                    .iter()
                    .position(|layer| &layer.key == key)
                else {
                    return Err("cannot remove absent layer".into());
                };
                let mut next_layers = self.history.layers().to_vec();
                next_layers.remove(pos);

                let prev_history = self.history.clone();
                let prev_selection = self.selection.clone();
                let prev_base = self.base;

                self.editor.set_layers(next_layers.clone())?;
                if let Err(err) = self.history.commit(self.editor.actor().rig(), next_layers) {
                    let _ = self.editor.set_layers(prev_history.layers().to_vec());
                    return Err(err);
                }
                self.base = next_base;

                Rollback::History(Box::new(HistoryRollback {
                    history: prev_history,
                    selection: prev_selection,
                    base: prev_base,
                }))
            }

            Request::Clear { .. } => {
                let next_base = self.next_base()?;
                if self.history.layers().is_empty() {
                    return Err("cannot clear empty layer stack".into());
                }

                let prev_history = self.history.clone();
                let prev_selection = self.selection.clone();
                let prev_base = self.base;

                self.editor.set_layers(Vec::new())?;
                if let Err(err) = self.history.commit(self.editor.actor().rig(), Vec::new()) {
                    let _ = self.editor.set_layers(prev_history.layers().to_vec());
                    return Err(err);
                }
                self.base = next_base;

                Rollback::History(Box::new(HistoryRollback {
                    history: prev_history,
                    selection: prev_selection,
                    base: prev_base,
                }))
            }

            Request::Undo { .. } => {
                let next_base = self.next_base()?;
                let prev_base = self.base;
                self.history.undo()?;
                if let Err(err) = self.editor.set_layers(self.history.layers().to_vec()) {
                    let _ = self.history.redo();
                    return Err(err);
                }
                self.base = next_base;
                Rollback::Undo { base: prev_base }
            }

            Request::Redo { .. } => {
                let next_base = self.next_base()?;
                let prev_base = self.base;
                self.history.redo()?;
                if let Err(err) = self.editor.set_layers(self.history.layers().to_vec()) {
                    let _ = self.history.undo();
                    return Err(err);
                }
                self.base = next_base;
                Rollback::Redo { base: prev_base }
            }

            Request::Save { name } => {
                if frame.is_some() {
                    return Err("save request does not accept 'frame'".into());
                }
                project::save(self, name)?;
                Rollback::None
            }

            Request::Load { name, .. } => {
                let next_base = self.next_base()?;
                let snapshot = Box::new(FullRollback {
                    history: self.history.clone(),
                    driver: self.driver.clone(),
                    controls: self.editor.actor().controls().clone(),
                    time: self.editor.time(),
                    selection: self.selection.clone(),
                    base: self.base,
                });
                project::load(self, name)?;
                self.base = next_base;
                Rollback::Full(snapshot)
            }
        };

        let mut response = match reply::make(self, &req) {
            Ok(value) => value,
            Err(err) => {
                self.apply_rollback(rollback);
                return Err(err);
            }
        };

        if let Some(frame_name) = frame.as_deref() {
            let next_id = match self.next_render_id() {
                Ok(id) => id,
                Err(err) => {
                    self.apply_rollback(rollback);
                    return Err(err);
                }
            };
            if let Err(err) = self
                .output
                .write(self.editor.actor(), &self.dir, frame_name)
            {
                self.apply_rollback(rollback);
                return Err(err);
            }
            self.record_frame(next_id);
            if let Value::Object(ref mut map) = response {
                map.insert("render_id".into(), Value::from(next_id));
            }
        }

        Ok(response)
    }

    fn apply_driver_update<F>(&mut self, next_time: f64, update: F) -> Result<Rollback, String>
    where
        F: FnOnce(&mut Driver) -> Result<Values, String>,
    {
        let prev_driver = self.driver.clone();
        let prev_controls = self.editor.actor().controls().clone();
        let prev_time = self.editor.time();

        let controls = match update(&mut self.driver) {
            Ok(controls) => controls,
            Err(err) => {
                self.driver = prev_driver;
                return Err(err);
            }
        };

        if let Err(err) = self.editor.evaluate(&controls, next_time) {
            self.driver = prev_driver;
            let _ = self.editor.evaluate(&prev_controls, prev_time);
            return Err(err);
        }

        Ok(Rollback::Pose {
            driver: Box::new(prev_driver),
            controls: prev_controls,
            time: prev_time,
        })
    }

    fn pick_from_frame(&self, xy: [u32; 2], render_id: u64) -> Result<ParticleKey, String> {
        let snapshot = self
            .frames
            .iter()
            .find(|frame| frame.id == render_id)
            .ok_or_else(|| format!("unknown or expired render_id: {render_id}"))?;
        if snapshot.base != self.base {
            return Err(format!(
                "stale render_id {render_id}: frame base {} does not match current base {}",
                snapshot.base, self.base
            ));
        }
        if snapshot.time.to_bits() == self.editor.time().to_bits()
            && snapshot.controls == *self.editor.actor().controls()
        {
            return pick(self.editor.actor(), xy);
        }
        let mut scratch = Editor::new(Arc::clone(&self.rig));
        scratch.evaluate(&snapshot.controls, snapshot.time)?;
        let layers = self.editor.layers();
        if !layers.is_empty() {
            scratch.set_layers(layers.to_vec())?;
        }
        pick(scratch.actor(), xy)
    }

    fn next_base(&self) -> Result<u64, String> {
        self.base
            .checked_add(1)
            .ok_or_else(|| "base revision overflow".to_string())
    }

    fn next_render_id(&self) -> Result<u64, String> {
        self.render_id
            .checked_add(1)
            .ok_or_else(|| "render_id overflow".to_string())
    }

    fn record_frame(&mut self, id: u64) {
        self.render_id = id;
        if self.frames.len() >= MAX_FRAME_SNAPSHOTS {
            self.frames.pop_front();
        }
        self.frames.push_back(FrameSnapshot {
            id,
            base: self.base,
            time: self.editor.time(),
            controls: self.editor.actor().controls().clone(),
        });
    }

    fn apply_rollback(&mut self, rollback: Rollback) {
        match rollback {
            Rollback::None => {}
            Rollback::Selection(selection) => {
                self.selection = selection;
            }
            Rollback::Pose {
                driver,
                controls,
                time,
            } => {
                self.driver = *driver;
                let _ = self.editor.evaluate(&controls, time);
            }
            Rollback::Time { controls, time } => {
                let _ = self.editor.evaluate(&controls, time);
            }
            Rollback::History(snapshot) => {
                self.history = snapshot.history;
                self.selection = snapshot.selection;
                self.base = snapshot.base;
                let _ = self.editor.set_layers(self.history.layers().to_vec());
            }
            Rollback::Undo { base } => {
                let _ = self.history.redo();
                self.base = base;
                let _ = self.editor.set_layers(self.history.layers().to_vec());
            }
            Rollback::Redo { base } => {
                let _ = self.history.undo();
                self.base = base;
                let _ = self.editor.set_layers(self.history.layers().to_vec());
            }
            Rollback::Full(snapshot) => {
                self.history = snapshot.history;
                self.driver = snapshot.driver;
                self.selection = snapshot.selection;
                self.base = snapshot.base;
                let _ = self.editor.set_layers(self.history.layers().to_vec());
                let _ = self.editor.evaluate(&snapshot.controls, snapshot.time);
            }
        }
    }
}
