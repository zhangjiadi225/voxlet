//! Reconstruct the preview from the same decoded product, clip and camera as
//! entity render. Only resolved source membership crosses the edit boundary.
use crate::{
    playback::Replay,
    scene::{Frame, Region, Subject},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use voxlet_compiler::{entity::Product, pipelines::surface::probes::Detail};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RegionQuery {
    pub rep: String,
    pub action: String,
    pub time_ms: u32,
    pub size: [u32; 2],
    pub region: Region,
    #[serde(default)]
    pub revision: Option<String>,
    #[serde(default)]
    pub view_deg: Option<[f32; 2]>,
    #[serde(default)]
    pub detail: Detail,
    #[serde(default)]
    pub part: Option<String>,
    #[serde(default)]
    pub patch: Option<String>,
    #[serde(default)]
    pub details: bool,
}

impl RegionQuery {
    pub(super) fn check_revision(&self, revision: &str) -> Result<(), String> {
        if self.revision.as_deref().is_some_and(|v| v != revision) {
            return Err("stale preview revision, refresh before probing".into());
        }
        Ok(())
    }

    pub(super) fn inspect(
        &self,
        product: &Product,
        actor: String,
        revision: &str,
    ) -> Result<Value, String> {
        let mut replay = Replay::new(&product.bundle);
        if let Some([yaw, pitch]) = self.view_deg {
            if !yaw.is_finite() || !pitch.is_finite() {
                return Err("expected finite preview angles".into());
            }
            replay.sim.camera.yaw_rad = yaw.to_radians();
            replay.sim.camera.pitch_rad = pitch.to_radians();
        }
        replay.play(&actor, &self.action)?;
        let observed = replay.at(self.time_ms)?;
        let pose = observed.actor(&actor)?;
        let subject = Subject {
            actor,
            part: self.part.clone(),
            patch: self.patch.clone(),
        };
        let frame = Frame::new(product, &observed, self.size, self.detail)?;
        let mut evidence =
            frame.probe_region(&self.region, Some(&subject), self.details, |_| {
                Ok((revision, self.rep.as_str()))
            })?;
        let camera = observed.frame.camera;
        evidence["preview"] = json!({
            "rep": self.rep, "actor": subject.actor, "requested_clip": pose.requested,
            "actual_clip": pose.resolved, "time_ms": observed.frame.time_ms,
            "view_rad": [camera.yaw_rad, camera.pitch_rad],
            "target": camera.target.to_array(), "ortho_height": camera.ortho_height_voxels
        });
        Ok(evidence)
    }
}
