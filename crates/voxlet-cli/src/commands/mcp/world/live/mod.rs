//! One bounded, read-only preparation at a time. The worker never touches
//! playback, GPU resources, publication state or the writer lock.
mod apply;
use super::{Loaded, McpSession};
pub(super) use apply::Undo;
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    path::Path,
    thread::{self, JoinHandle},
};
use voxlet_authoring::repository::{PreparedEdit, PreviewEdit};

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Request {
    Status,
    Prepare {
        generation: u64,
        edit: PreviewEdit,
    },
    Apply {
        job_id: u64,
    },
    Cancel {
        job_id: u64,
    },
    Undo {
        generation: u64,
    },
    Stage {
        generation: u64,
        library: String,
        scene: String,
        operation_id: Option<String>,
    },
}

type Work = JoinHandle<Result<PreparedEdit, String>>;
enum State {
    Running(Work),
    Ready(Result<PreparedEdit, String>),
}

#[derive(Default)]
pub(in crate::commands::mcp) struct Queue {
    id: u64,
    generation: u64,
    job: Option<State>,
    cancelled: Option<Work>,
}

impl Queue {
    pub(in crate::commands::mcp) fn invalidate(&mut self) {
        if let Some(State::Running(worker)) = self.job.take() {
            self.cancelled = Some(worker);
        }
    }

    fn poll(&mut self) {
        if self.cancelled.as_ref().is_some_and(|w| w.is_finished()) {
            self.cancelled.take();
        }
        if matches!(&self.job, Some(State::Running(worker)) if worker.is_finished()) {
            if let Some(State::Running(worker)) = self.job.take() {
                self.job = Some(State::Ready(
                    worker
                        .join()
                        .unwrap_or_else(|_| Err("world preparation failed".into())),
                ));
            }
        }
    }

    fn check(&self, id: u64, generation: u64) -> Result<(), String> {
        if self.job.is_none() || self.id != id || self.generation != generation {
            return Err("unknown or stale world job".into());
        }
        Ok(())
    }

    fn status(&self) -> Value {
        match &self.job {
            Some(State::Running(_)) => json!({"job_id":self.id,"state":"preparing"}),
            Some(State::Ready(Ok(plan))) => {
                json!({"job_id":self.id,"state":"ready","plan":plan.summary()})
            }
            Some(State::Ready(Err(error))) => {
                json!({"job_id":self.id,"state":"failed","error":error})
            }
            None if self.cancelled.is_some() => json!({"state":"cancelling"}),
            None => json!({"state":"idle"}),
        }
    }
}

pub(in crate::commands::mcp) fn call(
    session: &mut McpSession,
    args: &Value,
) -> Result<Value, String> {
    let request = Request::deserialize(args).map_err(|e| e.to_string())?;
    let loaded = session
        .world
        .as_ref()
        .ok_or("load a composed scene directory first")?;
    let root = session
        .source_path
        .as_deref()
        .ok_or("missing source directory")?;
    let mounted = loaded.live.mounted().clone();
    let queue = &mut session.jobs;
    queue.poll();
    let generation = session.generation;
    let check = |expected: u64| {
        if generation == expected {
            Ok(())
        } else {
            Err("stale generation, query world edit status")
        }
    };
    match request {
        Request::Status => Ok(json!({
            "generation":generation,"base_scene_id":mounted.id(),"base_revision":mounted.revision(),
            "depth":loaded.history.len(),"actors":queue.job.is_none().then_some(&loaded.cast.actors),"job":queue.status(),
        })),
        Request::Prepare {
            generation: expected,
            edit,
        } => {
            check(expected)?;
            if queue.job.is_some() || queue.cancelled.is_some() {
                return Err("a world edit is already pending".into());
            }
            match (loaded.history.last(), &edit.paint) {
                (Some(Undo::Actors { .. }), Some(_)) | (Some(Undo::Paint { .. }), None) => {
                    return Err(
                        "stage or undo the current preview before switching edit kinds".into(),
                    )
                }
                (Some(Undo::Paint { stroke, .. }), Some(next)) => {
                    if stroke.asset != next.asset {
                        return Err("stage or undo the current paint asset first".into());
                    }
                    if loaded
                        .history
                        .iter()
                        .any(|entry| matches!(entry,Undo::Paint{stroke,..} if stroke.id==next.id))
                    {
                        return Err("duplicate preview stroke id".into());
                    }
                }
                _ => {}
            }
            let live = loaded.live.clone();
            let current = loaded.cast.actors.clone();
            let worker = thread::Builder::new()
                .name("voxlet-world-edit".into())
                .spawn(move || live.prepare(&current, edit))
                .map_err(|e| e.to_string())?;
            queue.id = queue.id.wrapping_add(1);
            queue.generation = generation;
            queue.job = Some(State::Running(worker));
            Ok(queue.status())
        }
        Request::Cancel { job_id } => {
            queue.check(job_id, generation)?;
            queue.invalidate();
            Ok(json!({"cancelled":job_id,"generation":generation}))
        }
        Request::Apply { job_id } => {
            queue.check(job_id, generation)?;
            if matches!(queue.job, Some(State::Running(_))) {
                return Ok(queue.status());
            }
            let Some(State::Ready(result)) = queue.job.take() else {
                return Err("unknown world job".into());
            };
            let plan = result?;
            let root = Path::new(root).to_owned();
            let result = mounted.with_current(&root, || apply::commit(session, Some(&plan)));
            if result.is_err() {
                session.jobs.job = Some(State::Ready(Ok(plan)));
            }
            result
        }
        Request::Undo {
            generation: expected,
        } => {
            check(expected)?;
            if queue.job.is_some() {
                return Err("cancel the pending job first".into());
            }
            apply::commit(session, None)
        }
        Request::Stage {
            generation: expected,
            library,
            scene,
            operation_id,
        } => {
            check(expected)?;
            if queue.job.is_some() || loaded.history.is_empty() {
                return Err("stage needs an applied preview and no pending job".into());
            }
            let strokes: Vec<_> = loaded
                .history
                .iter()
                .filter_map(|step| match step {
                    Undo::Paint { stroke, .. } => Some(stroke),
                    _ => None,
                })
                .collect();
            loaded.live.stage(
                Path::new(root),
                Path::new(&library),
                &scene,
                &loaded.cast.actors,
                &strokes,
                operation_id.as_deref(),
            )
        }
    }
}
