//! Scene bounds, ground and lighting. Serialized names and defaults are shared by old and new scenes.

use serde::{Deserialize, Serialize};

/// Walkable surface with an optional arch over a rectangular footprint.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ElevatedDeckSpan {
    pub id: String,
    pub x_min: f32,
    pub x_max: f32,
    pub y_min: f32,
    pub y_max: f32,
    pub edge_z: f32,
    pub crown_rise_z: f32,
    /// `0` = flat, `1` = arch along X, `2` = arch along Y.
    pub arch_axis: u8,
}

impl ElevatedDeckSpan {
    pub fn sample_z(&self, x: f32, y: f32) -> Option<f32> {
        if x < self.x_min || x > self.x_max || y < self.y_min || y > self.y_max {
            return None;
        }
        match self.arch_axis {
            1 => {
                let span = (self.x_max - self.x_min).max(1e-3);
                let u = ((x - self.x_min) / span).clamp(0.0, 1.0);
                let arch = (u * std::f32::consts::PI).sin().powf(0.85);
                Some(self.edge_z + self.crown_rise_z * arch)
            }
            2 => {
                let span = (self.y_max - self.y_min).max(1e-3);
                let u = ((y - self.y_min) / span).clamp(0.0, 1.0);
                let arch = (u * std::f32::consts::PI).sin().powf(0.85);
                Some(self.edge_z + self.crown_rise_z * arch)
            }
            _ => Some(self.edge_z + self.crown_rise_z),
        }
    }
}

/// Point light for quantized night illumination.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct PointLightSpec {
    pub position: [f32; 3],
    pub color_rgb: [f32; 3],
    pub radius: f32,
    pub intensity: f32,
    pub flicker_phase: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WaterRegionSpec {
    pub x_min: f32,
    pub x_max: f32,
    pub y_min: f32,
    pub y_max: f32,
    pub surface_z: f32,
    pub flow_velocity: [f32; 2],
    pub deep_color_rgba: [u8; 4],
    pub shallow_color_rgba: [u8; 4],
    pub foam_color_rgba: [u8; 4],
    pub reflection_strength: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct EnvironmentSpec {
    pub world_min: [f32; 3],
    pub world_max: [f32; 3],
    pub base_ground_z: f32,
    /// Optional 2D terrain heightfield (`grid_w * grid_d` height values covering `world_min.xy .. world_max.xy`).
    pub height_grid_dims: [u32; 2],
    pub height_grid_z: Vec<f32>,
    pub elevated_decks: Vec<ElevatedDeckSpan>,
    pub water: Option<WaterRegionSpec>,
    pub lights: Vec<PointLightSpec>,
    /// Lighting blend from day (`0.0`) to night (`1.0`).
    pub night_blend: f32,
    pub wind_direction: [f32; 2],
    pub wind_strength: f32,
    /// Day and night background colors retain their original serialized names.
    pub silk_bg_day_rgba: [u8; 4],
    pub silk_bg_night_rgba: [u8; 4],
    #[serde(
        default,
        with = "crate::staging::wire",
        skip_serializing_if = "Option::is_none"
    )]
    pub staging: Option<crate::staging::Staging>,
    #[serde(
        default,
        with = "crate::interactions::wire",
        skip_serializing_if = "crate::interactions::Interactions::is_empty"
    )]
    pub interactions: crate::interactions::Interactions,
}

impl Default for EnvironmentSpec {
    fn default() -> Self {
        Self {
            world_min: [-200.0, -120.0, 0.0],
            world_max: [200.0, 120.0, 128.0],
            base_ground_z: 8.0,
            height_grid_dims: [0, 0],
            height_grid_z: Vec::new(),
            elevated_decks: Vec::new(),
            water: None,
            lights: Vec::new(),
            night_blend: 0.0,
            wind_direction: [0.85, 0.35],
            wind_strength: 1.0,
            silk_bg_day_rgba: [232, 216, 184, 255],
            silk_bg_night_rgba: [18, 24, 42, 255],
            staging: None,
            interactions: Default::default(),
        }
    }
}
