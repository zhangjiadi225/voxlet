//! Locked, repeatable calibration renders. A reference atlas is never sampled by the renderer.
use super::{CameraState, HostPacket, VoxletSimulation};
use serde::Deserialize;
use std::{collections::HashSet, path::Path};

#[derive(Deserialize)]
pub(super) struct Study {
    frozen_camera: Camera,
    pub frozen_render: Settings,
    pub views: Vec<Sample>,
}

#[derive(Deserialize)]
struct Camera {
    projection: String,
    target: [f32; 3],
    yaw_deg: f32,
    pitch_deg: f32,
    ortho_height: f32,
    size: [u32; 2],
    parallax: f32,
}

#[derive(Deserialize)]
pub(super) struct Settings {
    pub shading: String,
    pub detail: Option<voxlet_format::surfel::SurfelDetail>,
    pub outline: bool,
    pub lod_bias: f32,
    pub particle_budget: u32,
    secondary_motion: bool,
    auto_tour: bool,
}

#[derive(Deserialize)]
pub(super) struct Sample {
    pub view_id: String,
    pub time_ms: u64,
    pub role: String,
}

impl Study {
    pub fn read(path: &Path) -> Result<Self, String> {
        let manifest: Self =
            serde_json::from_slice(&std::fs::read(path).map_err(|e| e.to_string())?)
                .map_err(|e| format!("invalid calibration manifest: {e}"))?;
        let c = &manifest.frozen_camera;
        let r = &manifest.frozen_render;
        if c.projection != "orthographic"
            || c.parallax != 0.
            || c.ortho_height <= 0.
            || !c.ortho_height.is_finite()
            || !c.target.iter().all(|v| v.is_finite())
            || !c.yaw_deg.is_finite()
            || !(-90.0..=90.0).contains(&c.pitch_deg)
            || c.size.iter().any(|d| !(16..=4096).contains(d))
            || !matches!(r.shading.as_str(), "raw" | "anime")
            || r.particle_budget == 0
            || !(0.25..=2.).contains(&r.lod_bias)
            || r.secondary_motion
            || r.auto_tour
        {
            return Err(
                "expected a fixed orthographic calibration camera and valid render settings".into(),
            );
        }
        let mut ids = HashSet::new();
        if manifest.views.is_empty()
            || manifest.views.iter().any(|v| {
                v.view_id.is_empty()
                    || !v
                        .view_id
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
                    || !ids.insert(&v.view_id)
                    || !matches!(v.role.as_str(), "fit" | "holdout")
            })
        {
            return Err(
                "expected unique calibration view names and explicit fit/holdout roles".into(),
            );
        }
        Ok(manifest)
    }

    pub fn size(&self) -> [u32; 2] {
        self.frozen_camera.size
    }

    pub fn configure(&self, sim: &mut VoxletSimulation) {
        let c = &self.frozen_camera;
        sim.tour_playing = false;
        sim.parallax_strength = 0.;
        sim.secondary_motion_enabled = false;
        sim.camera = CameraState {
            target: c.target.into(),
            yaw_rad: c.yaw_deg.to_radians(),
            pitch_rad: c.pitch_deg.to_radians(),
            ortho_height_voxels: c.ortho_height,
        };
    }
}

pub(super) fn seek(
    sim: &mut VoxletSimulation,
    clip: Option<&str>,
    time_ms: u64,
) -> Result<(), String> {
    let actor = sim
        .bundle
        .actors
        .first()
        .ok_or("calibration requires a character")?;
    let clip = clip.ok_or("calibration requires --clip <action>")?;
    sim.try_apply_packet(HostPacket::SeekActorTimeMs {
        actor_id: actor.id.clone(),
        clip_id: clip.to_owned(),
        time_ms,
    })
}
