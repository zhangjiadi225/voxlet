use crate::runtime::VoxletEngineRuntime;
use wasm_bindgen::prelude::*;

/// In-memory timeline only. The host owns the referenced media and rendering.
#[wasm_bindgen]
pub struct WasmMediaSession(VoxletEngineRuntime);

#[wasm_bindgen(js_name = createMediaSession)]
pub fn create_media_session(manifest_json: &str) -> Result<WasmMediaSession, JsValue> {
    let mut runtime = VoxletEngineRuntime::new(0, 1);
    runtime
        .load_media_json(manifest_json)
        .map_err(|e| JsValue::from_str(&e))?;
    Ok(WasmMediaSession(runtime))
}

#[wasm_bindgen]
impl WasmMediaSession {
    #[wasm_bindgen(js_name = planJson)]
    pub fn plan_json(&self) -> Result<String, JsValue> {
        let plan = self
            .0
            .current_media_frame_plan()
            .ok_or_else(|| JsValue::from_str("no media session loaded"))?;
        let mut json = serde_json::to_value(&plan).map_err(|e| JsValue::from_str(&e.to_string()))?;
        // JavaScript numbers cannot represent every signed 64-bit presentation timestamp.
        json["pts"] = plan.pts.to_string().into();
        Ok(json.to_string())
    }

    #[wasm_bindgen(js_name = sendPacket)]
    pub fn send_packet(&mut self, packet_json: &str) -> Result<String, JsValue> {
        self.0
            .receive_media_packet(packet_json)
            .map_err(|e| JsValue::from_str(&e))?;
        self.plan_json()
    }
}
