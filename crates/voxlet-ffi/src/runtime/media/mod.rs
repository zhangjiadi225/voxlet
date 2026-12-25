//! JSON-only media sessions. A host can supply a manifest in memory on every platform.
use super::VoxletEngineRuntime;
use serde_json::{json, Value};
use voxlet_sim::media::{MediaFramePlan, MediaSessionSim};

impl VoxletEngineRuntime {
    /// Replace the current session only after parsing and validating the entire timeline.
    pub fn load_media_json(&mut self, manifest_json: &str) -> Result<(), String> {
        let manifest: Value = serde_json::from_str(manifest_json).map_err(|e| e.to_string())?;
        let sim = if manifest.get("payload").is_some() {
            MediaSessionSim::from_asset(
                serde_json::from_value(manifest).map_err(|e| e.to_string())?,
            )?
        } else {
            MediaSessionSim::new(serde_json::from_value(manifest).map_err(|e| e.to_string())?)?
        };
        self.media = Some(sim);
        Ok(())
    }

    pub fn receive_media_packet(&mut self, packet_json: &str) -> Result<String, String> {
        let sim = self.media.as_mut().ok_or("no media session loaded")?;
        sim.apply_packet(serde_json::from_str(packet_json).map_err(|e| e.to_string())?)?;
        Ok(json!({"frame_id":sim.frame_id(),"pts":sim.pts()}).to_string())
    }

    pub fn current_media_frame_plan(&self) -> Option<MediaFramePlan> {
        self.media.as_ref().map(MediaSessionSim::evaluate)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use voxlet_format::media::ReconstructionMode;

    #[test]
    fn in_memory_project_seeks_and_failed_reload_retains_session() {
        let mut rt = VoxletEngineRuntime::new(0, 1);
        let seek = r#"{"cmd":"seekMediaFrame","frame_id":1}"#;
        assert!(rt.receive_media_packet(seek).is_err());
        let tb = json!({"num":1,"den":90000});
        let project = json!({"schema_version":1,"id":"test","revision":3,
            "source":{"src_path":"memory","width":4,"height":3,"time_base":tb,"frame_count":2,"duration_us":100000,
                "color_space":"bt709","audio_tracks":0},
            "time_base":tb,"canvas":[4,3],"layers":[],"annotations":[],"edits":[],"shots":[],"audio":[],
            "frames":[{"frame_id":0,"pts":9,"duration":3000},{"frame_id":1,"pts":3009,"duration":6000}]});
        rt.load_media_json(&project.to_string()).unwrap();
        assert_eq!(
            rt.current_media_frame_plan().unwrap().reconstruction_mode,
            ReconstructionMode::SourceReference
        );
        rt.receive_packet(seek).unwrap();
        assert_eq!(rt.current_media_frame_plan().unwrap().pts, 3009);
        assert!(rt.load_media_json("{}").is_err());
        let reply = rt.receive_media_packet(seek).unwrap();
        assert_eq!(serde_json::from_str::<Value>(&reply).unwrap()["pts"], 3009);
    }

    #[test]
    fn asset_visibility_does_not_require_local_blobs() {
        let mut rt = VoxletEngineRuntime::new(0, 1);
        let asset = json!({"schema_version":1,"id":"still","revision":1,"entity_id":"item","kind":"image_layer","tags":[],
            "dominant_colors":[],"preview_rel_path":"preview.png","quality":{"status":"draft","mean_confidence":1.0},
            "provenance":{},"payload":{"kind":"image","data":{"frame_id":0,"anchor_px":[0,0],
                "rect":{"x":5,"y":10,"width":3,"height":4},"color":{"rel_path":"memory.png","width":3,"height":4},
                "visibility":"visible","provenance":"observed","confidence":1.0}}});
        rt.load_media_json(&asset.to_string()).unwrap();
        rt.receive_packet(r#"{"cmd":"setLayerVisible","layer_id":"still","visible":false}"#)
            .unwrap();
        let plan = rt.current_media_frame_plan().unwrap();
        assert!(!plan.layers[0].visible);
        assert_eq!(plan.canvas, [3, 4]);
        assert!(rt
            .receive_packet(r#"{"cmd":"seekMediaFrame","frame_id":1}"#)
            .is_err());
    }
}
