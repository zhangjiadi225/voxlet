//! Versioned reference-artwork calibration metadata (L3).
//!
//! Reference images, crops, anchors, camera locks, and fit transforms belong strictly
//! to the authoring project. Replacing or relinking a reference image invalidates
//! calibration evidence without rebuilding or altering playback artifacts.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use voxlet_format::fnv1a_64;

pub const CALIBRATION_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CalibrationRole {
    Fit,
    Holdout,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReferenceImageRef {
    pub content_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path_hint: Option<String>,
    pub license_scope: String,
    pub natural_size: [u32; 2],
    pub crop_rect: [u32; 4],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnchorRole {
    Fit,
    Validation,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CalibrationAnchor {
    pub id: String,
    pub role: AnchorRole,
    pub image_px: [f32; 2],
    pub canvas_px: [f32; 2],
    #[serde(default = "default_true")]
    pub visible: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LockedTransform {
    pub tx: f32,
    pub ty: f32,
    pub rotation_rad: f32,
    pub scale: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FrozenCamera {
    pub target: [f32; 3],
    pub yaw_deg: f32,
    pub pitch_deg: f32,
    pub ortho_height: f32,
    pub size: [u32; 2],
    #[serde(default)]
    pub parallax: f32,
    #[serde(default = "default_true")]
    pub pixel_snap: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FrozenRenderSettings {
    pub lighting: String,
    pub shading: String,
    pub outline: bool,
    pub detail: String,
    pub lod_bias: f32,
    pub particle_budget: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CalibrationView {
    pub view_id: String,
    pub role: CalibrationRole,
    pub yaw_deg: f32,
    pub time_ms: u32,
    pub camera: FrozenCamera,
    pub render: FrozenRenderSettings,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference: Option<ReferenceImageRef>,
    #[serde(default)]
    pub anchors: Vec<CalibrationAnchor>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locked_transform: Option<LockedTransform>,
    #[serde(default)]
    pub locked: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CalibrationProject {
    pub schema_version: u32,
    pub entity_id: String,
    pub entity_revision: String,
    pub views: BTreeMap<String, CalibrationView>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum CalibrationEvidenceStatus {
    Valid,
    Stale { reasons: Vec<String> },
    MissingReference { view_id: String },
}

impl CalibrationProject {
    pub fn validate(&self) -> Result<(), String> {
        if self.schema_version != CALIBRATION_SCHEMA_VERSION {
            return Err(format!(
                "unsupported calibration schema_version {}",
                self.schema_version
            ));
        }
        if self.entity_id.trim().is_empty() || self.entity_revision.trim().is_empty() {
            return Err("calibration requires entity_id and entity_revision".into());
        }
        for (id, view) in &self.views {
            if id != &view.view_id {
                return Err(format!("calibration view key mismatch: {id}"));
            }
            let mut ids = std::collections::BTreeSet::new();
            if id.trim().is_empty()
                || view.anchors.iter().any(|a| {
                    a.id.trim().is_empty()
                        || !ids.insert(&a.id)
                        || a.image_px
                            .iter()
                            .chain(&a.canvas_px)
                            .any(|x| !x.is_finite())
                })
            {
                return Err(format!("{id}: invalid or duplicate calibration anchor"));
            }
            if !view.yaw_deg.is_finite()
                || !view.camera.yaw_deg.is_finite()
                || !(-90.0..=90.0).contains(&view.camera.pitch_deg)
                || view.camera.target.iter().any(|v| !v.is_finite())
                || view.render.particle_budget == 0
                || !view.render.lod_bias.is_finite()
                || view.render.lod_bias <= 0.0
                || !view.camera.ortho_height.is_finite()
                || view.camera.ortho_height <= 0.0
                || view.camera.parallax != 0.0
                || view.camera.size.contains(&0)
            {
                return Err(format!("{id}: invalid frozen orthographic camera"));
            }
            // A held-out crop may share a predeclared, frozen framing.
            // Its labels never take part in solving that transform.
            if view.role == CalibrationRole::Holdout
                && (view.anchors.iter().any(|a| a.role == AnchorRole::Fit)
                    || (view.locked_transform.is_some() && !view.locked))
            {
                return Err(format!(
                    "{id}: holdout cannot supply fit anchors or an unlocked transform"
                ));
            }
            if let Some(t) = &view.locked_transform {
                if !t.tx.is_finite()
                    || !t.ty.is_finite()
                    || !t.rotation_rad.is_finite()
                    || !t.scale.is_finite()
                    || t.scale <= 0.0
                {
                    return Err(format!("{id}: invalid locked fit transform"));
                }
            }
            if let Some(img) = &view.reference {
                if img.content_id.len() != 16
                    || !img.content_id.bytes().all(|b| b.is_ascii_hexdigit())
                    || img.natural_size.contains(&0)
                    || img.crop_rect[2] == 0
                    || img.crop_rect[3] == 0
                    || img.crop_rect[0].saturating_add(img.crop_rect[2]) > img.natural_size[0]
                    || img.crop_rect[1].saturating_add(img.crop_rect[3]) > img.natural_size[1]
                {
                    return Err(format!("{id}: invalid reference image metadata"));
                }
            }
            let fit_visible: Vec<_> = view
                .anchors
                .iter()
                .filter(|a| a.role == AnchorRole::Fit && a.visible)
                .collect();
            if view.locked && view.role == CalibrationRole::Fit {
                if fit_visible.len() < 2 {
                    return Err(format!(
                        "{id}: locked fit view requires >= 2 visible anchors"
                    ));
                }
                for i in 0..fit_visible.len() {
                    for j in (i + 1)..fit_visible.len() {
                        let ds = ((fit_visible[i].image_px[0] - fit_visible[j].image_px[0])
                            .powi(2)
                            + (fit_visible[i].image_px[1] - fit_visible[j].image_px[1]).powi(2))
                        .sqrt();
                        let dt = ((fit_visible[i].canvas_px[0] - fit_visible[j].canvas_px[0])
                            .powi(2)
                            + (fit_visible[i].canvas_px[1] - fit_visible[j].canvas_px[1]).powi(2))
                        .sqrt();
                        if ds < 2.0 || dt < 2.0 {
                            return Err(format!("{id}: coincident fit anchors"));
                        }
                    }
                }
            }
        }
        Ok(())
    }

    pub fn revision_id(&self) -> Result<String, String> {
        self.validate()?;
        let bytes = serde_json::to_vec(self).map_err(|e| e.to_string())?;
        Ok(format!("{:016x}", fnv1a_64(&bytes)))
    }

    /// Check whether calibration evidence remains valid for the current entity revision
    /// and available reference artwork. Missing artwork pauses comparison for that view
    /// without blocking normal runtime playback.
    pub fn evaluate_freshness(
        &self,
        active_entity_revision: &str,
        expected_camera: Option<&FrozenCamera>,
        mut has_image: impl FnMut(&ReferenceImageRef) -> bool,
    ) -> CalibrationEvidenceStatus {
        let mut reasons = Vec::new();
        if self.entity_revision != active_entity_revision {
            reasons.push(format!(
                "entity revision changed ({} -> {})",
                self.entity_revision, active_entity_revision
            ));
        }
        for (id, view) in &self.views {
            if let Some(cam) = expected_camera {
                if &view.camera != cam {
                    reasons.push(format!("{id}: frozen camera settings changed"));
                }
            }
            if let Some(img) = &view.reference {
                if !has_image(img) && reasons.is_empty() {
                    return CalibrationEvidenceStatus::MissingReference {
                        view_id: id.clone(),
                    };
                }
            }
        }
        if reasons.is_empty() {
            CalibrationEvidenceStatus::Valid
        } else {
            CalibrationEvidenceStatus::Stale { reasons }
        }
    }

    /// Relink one view's reference image and return the updated project revision.
    /// Does not modify any entity source or playback artifact.
    pub fn with_relinked_reference(
        &self,
        view_id: &str,
        image: ReferenceImageRef,
    ) -> Result<Self, String> {
        let mut next = self.clone();
        let view = next
            .views
            .get_mut(view_id)
            .ok_or_else(|| format!("unknown calibration view {view_id}"))?;
        let image_changed = view
            .reference
            .as_ref()
            .is_some_and(|old| old.content_id != image.content_id);
        view.reference = Some(image);
        if image_changed {
            view.locked = false;
            view.locked_transform = None;
        }
        next.validate()?;
        Ok(next)
    }
}
