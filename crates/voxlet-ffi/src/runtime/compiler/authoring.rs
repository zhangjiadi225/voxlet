use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
};
use voxlet_authoring::portable::{Output, Request, Session, SessionCommand};
use voxlet_compiler::media::storage::{local_path, write_bytes, ScratchDir};

// Native hosts already dispatch compiler requests on worker threads. Only
// hold the table lock for lookup. Independent sessions can compile in parallel.
type Handle = Arc<Mutex<Option<Session>>>;
static SESSIONS: Mutex<BTreeMap<String, Handle>> = Mutex::new(BTreeMap::new());
const LOCK_ERROR: &str = "authoring session unavailable";
const CLOSED: &str = "unknown or closed authoring session";

pub(super) fn start() -> Result<Value, String> {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let id = NEXT.fetch_add(1, Ordering::Relaxed).to_string();
    SESSIONS
        .lock()
        .map_err(|_| LOCK_ERROR)?
        .insert(id.clone(), Arc::new(Mutex::new(Some(Session::default()))));
    Ok(json!({"ok":true,"session":id}))
}

pub(super) fn step(
    id: &str,
    command: SessionCommand,
    out_dir: Option<String>,
) -> Result<Value, String> {
    let handle = SESSIONS
        .lock()
        .map_err(|_| LOCK_ERROR)?
        .get(id)
        .cloned()
        .ok_or(CLOSED)?;
    let output = handle
        .lock()
        .map_err(|_| LOCK_ERROR)?
        .as_mut()
        .ok_or(CLOSED)?
        .execute(command)?;
    publish(output, out_dir)
}

pub(super) fn close(id: &str) -> Result<Value, String> {
    let handle = SESSIONS
        .lock()
        .map_err(|_| LOCK_ERROR)?
        .remove(id)
        .ok_or(CLOSED)?;
    handle.lock().map_err(|_| LOCK_ERROR)?.take();
    Ok(json!({"ok":true}))
}

pub(super) fn execute(request: Request, out_dir: Option<String>) -> Result<Value, String> {
    publish(request.run()?, out_dir)
}

/// The host chooses a new output directory. Never merge a build into an
/// existing revision ledger, and never take a destination from the document.
fn publish(output: Output, out_dir: Option<String>) -> Result<Value, String> {
    let names: Vec<_> = output.files.keys().cloned().collect();
    if !output.files.is_empty() {
        let dir = Path::new(
            out_dir
                .as_deref()
                .ok_or("authoring export requires out_dir")?,
        );
        let scratch = ScratchDir::new(dir.parent().ok_or("missing output parent")?)
            .map_err(|e| e.to_string())?;
        for (key, bytes) in output.files {
            let path = local_path(scratch.path(), &key).map_err(|e| e.to_string())?;
            write_bytes(&path, &bytes).map_err(|e| e.to_string())?;
        }
        scratch.publish(dir).map_err(|e| e.to_string())?;
    }
    Ok(json!({"ok":true,"op":"author","result":output.result,"out_dir":out_dir,"files":names}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::compiler::execute_compiler_json;
    use std::fs;
    use voxlet_compiler::entity::EntityBuildReport;

    #[test]
    fn session_ownership_survives_thread_changes_and_ends_at_close() {
        fn call(request: Value) -> Value {
            serde_json::from_str(&execute_compiler_json(&request.to_string())).unwrap()
        }
        let start = || call(json!({"op":"start_authoring"}))["session"].clone();
        let a = start();
        let b = start();
        assert_ne!(a, b);
        let request = json!({"op":"author_step","session":a,"request":{"op":"append","text":"{","sequence":0}});
        let other = request.clone();
        let answer = std::thread::spawn(move || call(other)).join().unwrap();
        assert_eq!(answer["result"]["next_sequence"], 1);
        assert_eq!(call(request.clone())["ok"], false);
        let mut separate = request.clone();
        separate["session"] = b.clone();
        assert_eq!(call(separate)["ok"], true);
        for id in [a, b] {
            assert_eq!(
                call(json!({"op":"close_authoring","session":id}))["ok"],
                true
            );
        }
        assert_eq!(call(request)["ok"], false);
    }

    #[test]
    fn native_export_is_reusable_without_replacing_existing_files() {
        let root = ScratchDir::new(&std::env::temp_dir()).unwrap();
        let dir = root.path().join("unit");
        let source = json!({"schema_version":2,"entity_id":"plank","parts":{"wood":{"role":"deck"}},
        "representations":{"solid":{"kind":"surface","spacing":0.25,"nodes":{"wood":{"patches":{
            "top":{"shape":{"kind":"plane","size":[2,1]},"material":{"rgb":[181,136,66]}}
        }}}}}});
        let call = |payload: Value| -> Value {
            serde_json::from_str(&execute_compiler_json(&payload.to_string())).unwrap()
        };
        let mut request = json!({"op":"author","request":{"op":"build","source":source}});
        assert_eq!(call(request.clone())["ok"], false);
        request["out_dir"] = json!(dir);
        let first = call(request.clone());
        assert_eq!(first["ok"], true, "{first}");
        let report: EntityBuildReport = serde_json::from_value(first["result"].clone()).unwrap();
        report.representations["solid"].verify(&dir).unwrap();
        assert_eq!(first["files"].as_array().unwrap().len(), 5);
        let guard = dir.join("unrelated");
        fs::write(&guard, b"keep").unwrap();
        assert_eq!(call(request)["ok"], false);
        assert_eq!(fs::read(guard).unwrap(), b"keep");
        let read = call(
            json!({"op":"author","request":{"op":"query","source":source,"request":{"op":"describe"}}}),
        );
        assert_eq!(read["ok"], true, "{read}");
        assert_eq!(read["files"], json!([]));
    }
}
