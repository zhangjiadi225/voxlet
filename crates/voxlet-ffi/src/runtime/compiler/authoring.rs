use serde_json::{json, Value};
use std::path::Path;
use voxlet_authoring::portable::Request;
use voxlet_compiler::media::storage::{local_path, write_bytes, ScratchDir};

/// The host chooses a new output directory. Never merge a build into an
/// existing revision ledger, and never take a destination from the document.
pub(super) fn execute(request: Request, out_dir: Option<String>) -> Result<Value, String> {
    let output = request.run()?;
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
