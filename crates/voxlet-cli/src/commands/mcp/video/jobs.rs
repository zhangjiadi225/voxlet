//! Cooperative cancellation is checked on both sides of each adapter call.
//! Once the last adapter result is accepted the compiler owns the atomic publish.
use super::{video, MediaResult};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{SystemTime, UNIX_EPOCH};
use voxlet_compiler::media::storage::{local_path, read_json, write_json};
use voxlet_compiler::pipelines::video::*;

struct Job {
    path: PathBuf,
    status: Mutex<Value>,
}

impl Job {
    fn update(&self, edit: impl FnOnce(&mut Value)) -> io::Result<Value> {
        let mut status = self.status.lock().unwrap();
        edit(&mut status);
        write_json(&self.path, &*status)?;
        Ok(status.clone())
    }

    fn checkpoint(&self, completed: usize) -> io::Result<()> {
        let status = self.update(|s| {
            if s["status"] == "cancelling" {
                return;
            }
            let count = s["completed"].as_u64().unwrap() + completed as u64;
            let total = s["total"].as_u64().unwrap();
            s["completed"] = json!(count);
            s["progress"] = json!(count as f64 / total as f64);
            s["status"] = json!(if count == total {
                "committing"
            } else {
                "running"
            });
        })?;
        if status["status"] == "cancelling" {
            return Err(io::Error::other("cancelled"));
        }
        Ok(())
    }
}

struct TrackedAdapter {
    inner: Box<dyn VideoAdapter + Send>,
    job: Arc<Job>,
}

impl VideoAdapter for TrackedAdapter {
    fn id(&self) -> &str {
        self.inner.id()
    }
    fn run(&self, request: &AdapterRequest<'_>) -> io::Result<AdapterResult> {
        self.job.checkpoint(0)?;
        let output = self.inner.run(request)?;
        self.job.checkpoint(request.frames.len())?;
        Ok(output)
    }
}

#[derive(Default)]
pub(in crate::commands::mcp) struct Jobs {
    active: HashMap<String, (Arc<Job>, JoinHandle<()>)>,
}

impl Drop for Jobs {
    fn drop(&mut self) {
        // A clean stdio shutdown must not leave a half-written job behind.
        for (_, (_, handle)) in self.active.drain() {
            let _ = handle.join();
        }
    }
}

impl Jobs {
    pub(super) fn start(
        &mut self,
        root: PathBuf,
        adapter: Box<dyn VideoAdapter + Send>,
        shots: Vec<String>,
        options: ExtractOptions,
    ) -> MediaResult<Value> {
        let root = root.canonicalize()?;
        let lock = video::project_lock(&root)?;
        let p = video::project(&root)?;
        let targets = if options.targets.is_empty() {
            &p.annotations
        } else {
            &options.targets
        };
        let tracks = targets
            .iter()
            .filter(|t| options.track_ids.is_empty() || options.track_ids.contains(&t.track_id))
            .count();
        let frames: usize = p
            .shots
            .iter()
            .filter(|s| shots.is_empty() || shots.contains(&s.id))
            .map(|s| (s.end_frame - s.start_frame) as usize)
            .sum();
        let id = format!(
            "{}-{}",
            std::process::id(),
            SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()
        );
        let status = json!({"job_id":id,"project_dir":root,"status":"queued","progress":0.0,
            "completed":0,"total":frames*tracks,"issues":[],"revision":p.revision});
        let path = local_path(&root, &format!("work/jobs/{id}.json"))?;
        write_json(&path, &status)?;
        let job = Arc::new(Job {
            path,
            status: Mutex::new(status.clone()),
        });
        let tracked = TrackedAdapter {
            inner: adapter,
            job: job.clone(),
        };
        let handle = std::thread::spawn(move || {
            let result = extract_video_layers(&root, &shots, &tracked, &options);
            drop(lock);
            let saved = tracked.job.update(|s| match result {
                Ok(project) => {
                    s["status"] = json!("completed");
                    s["progress"] = json!(1.);
                    s["revision"] = json!(project.revision);
                }
                Err(_) if s["status"] == "cancelling" => s["status"] = json!("cancelled"),
                Err(e) => {
                    s["status"] = json!("failed");
                    s["issues"] = json!([e.to_string()]);
                }
            });
            if let Err(e) = saved {
                eprintln!("failed to persist media job status: {e}");
            }
        });
        self.active.insert(id, (job, handle));
        Ok(status)
    }

    pub(super) fn query(&self, root: Option<&Path>, id: &str, cancel: bool) -> MediaResult<Value> {
        if id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit() || b == b'-') {
            return Err("invalid job_id".into());
        }
        if let Some((job, _)) = self.active.get(id) {
            if let Some(root) = root {
                if job.path != root.canonicalize()?.join(format!("work/jobs/{id}.json")) {
                    return Err("job belongs to another project".into());
                }
            }
            if cancel {
                return Ok(job.update(|s| {
                    if matches!(s["status"].as_str(), Some("queued" | "running")) {
                        s["status"] = json!("cancelling");
                    }
                })?);
            }
            return Ok(job.status.lock().unwrap().clone());
        }
        let dir = root.ok_or("unknown job_id; supply project_dir to read persisted jobs")?;
        let status: Value = read_json(&local_path(dir, &format!("work/jobs/{id}.json"))?)?;
        if status["job_id"] != id {
            return Err("job id mismatch".into());
        }
        if cancel {
            return Err("only the owning MCP session can cancel a running job".into());
        }
        Ok(status)
    }
}
