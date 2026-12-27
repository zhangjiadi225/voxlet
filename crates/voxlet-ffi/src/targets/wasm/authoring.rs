use voxlet_authoring::portable::{Output, Request, Session, SessionCommand};
use wasm_bindgen::prelude::*;

/// Compiler-enabled builds and their scene composer share the workspace release.
#[wasm_bindgen(js_name = sceneCompilerVersion)]
pub fn scene_compiler_version() -> String {
    env!("CARGO_PKG_VERSION").into()
}

/// Take the binary files individually and free the handle to discard unused files.
#[wasm_bindgen]
pub struct WasmAuthoringOutput(Output);

#[wasm_bindgen]
impl WasmAuthoringOutput {
    #[wasm_bindgen(getter, js_name = resultJson)]
    pub fn result_json(&self) -> String {
        self.0.result.to_string()
    }

    pub fn paths(&self) -> Vec<String> {
        self.0.files.keys().cloned().collect()
    }

    #[wasm_bindgen(js_name = takeFile)]
    pub fn take_file(&mut self, path: &str) -> Option<Vec<u8>> {
        self.0.files.remove(path)
    }
}

/// Does not require a canvas, GPU, file access or a running engine.
#[wasm_bindgen(js_name = authorEntity)]
pub fn author_entity(request_json: &str) -> Result<WasmAuthoringOutput, JsValue> {
    let request: Request = serde_json::from_str(request_json)
        .map_err(|e| JsValue::from_str(&format!("invalid authoring request: {e}")))?;
    request
        .run()
        .map(WasmAuthoringOutput)
        .map_err(|e| JsValue::from_str(&e))
}

/// A reusable compiler context. Freeing it drops the upload, active version
/// and draft. No state is kept in a global table on Web.
#[wasm_bindgen]
pub struct WasmAuthoringSession(Session);

#[wasm_bindgen(js_name = createAuthoringSession)]
pub fn create_authoring_session() -> WasmAuthoringSession {
    WasmAuthoringSession(Session::default())
}

#[wasm_bindgen]
impl WasmAuthoringSession {
    pub fn execute(&mut self, request_json: &str) -> Result<WasmAuthoringOutput, JsValue> {
        let command: SessionCommand = serde_json::from_str(request_json)
            .map_err(|e| JsValue::from_str(&format!("invalid authoring step: {e}")))?;
        self.0
            .execute(command)
            .map(WasmAuthoringOutput)
            .map_err(|e| JsValue::from_str(&e))
    }
}
