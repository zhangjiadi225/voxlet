//! Offline, deterministic multi-view calibration deviation reporting (N1).
//!
//! Strictly enforces holdout isolation: during `fitting_mode == true`, holdout
//! views and their labels are omitted completely so fitting tools cannot peek at them.
//! Missing artwork, occluded anchors, or unannotated regions are reported as
//! `unknown_items`, never coerced to zero error.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::calibration::{AnchorRole, CalibrationProject, CalibrationRole};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnchorError {
    pub anchor_id: String,
    pub px_delta: [f32; 2],
    pub px_error: f32,
    pub frame_ratio: f32,
    pub visible: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OcclusionCheck {
    pub pair: [String; 2],
    pub expected_front: String,
    pub actual_front: Option<String>,
    pub ok: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DeviationViewReport {
    pub view_id: String,
    pub role: CalibrationRole,
    pub contour_iou: Option<f32>,
    pub anchor_errors: Vec<AnchorError>,
    pub occlusion_checks: Vec<OcclusionCheck>,
    pub fine_line_breaks: Option<u32>,
    pub round_trip_flicker: Option<f32>,
    pub unknown_items: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DeviationReport {
    pub calibration_revision: String,
    pub entity_revision: String,
    pub rep: String,
    pub action: String,
    pub time_ms: u32,
    pub fitting_mode: bool,
    pub point_budget: u32,
    pub views: Vec<DeviationViewReport>,
}

/// Optional observed measurements for a single view captured offline.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ObservedViewMeasurement {
    pub contour_iou: Option<f32>,
    /// Observed screen-space anchor coordinates in pixels (`None` when occluded/unobserved).
    pub observed_anchors_px: BTreeMap<String, Option<[f32; 2]>>,
    pub occlusion_checks: Vec<OcclusionCheck>,
    pub fine_line_breaks: u32,
    pub round_trip_flicker: f32,
    /// Optional conflict notes (e.g. left/right reference discrepancy).
    #[serde(default)]
    pub notes: Vec<String>,
}

impl DeviationReport {
    /// Compute a reproducible deviation report with no AI service dependency.
    ///
    /// When `fitting_mode` is `true`, all `CalibrationRole::Holdout` views and labels
    /// are excluded from the output report so proposal tools cannot optimize against them.
    pub fn compute(
        project: &CalibrationProject,
        rep: &str,
        action: &str,
        time_ms: u32,
        fitting_mode: bool,
        point_budget: u32,
        observations: &BTreeMap<String, ObservedViewMeasurement>,
    ) -> Result<Self, String> {
        let cal_rev = project.revision_id()?;
        let mut views = Vec::new();
        for view in project.views.values() {
            if fitting_mode && view.role == CalibrationRole::Holdout {
                continue;
            }
            let frame_diag = match (&view.reference, &view.locked_transform) {
                (Some(image), Some(transform)) if view.locked => {
                    (image.crop_rect[2] as f32).hypot(image.crop_rect[3] as f32) * transform.scale
                }
                _ => (view.camera.size[0] as f32).hypot(view.camera.size[1] as f32),
            }
            .max(1.0);
            let mut unknown_items = Vec::new();
            let mut anchor_errors = Vec::new();
            let obs = observations.get(&view.view_id);

            if view.reference.is_none() {
                unknown_items.push("missing_reference_image".into());
            }
            if let Some(o) = obs {
                unknown_items.extend(o.notes.iter().cloned());
            } else {
                unknown_items.push("missing_rendered_observation".into());
            }

            let contour_iou = if view.reference.is_some() {
                match obs.and_then(|o| o.contour_iou) {
                    Some(v) if (0.0..=1.0).contains(&v) => Some(v),
                    _ => {
                        unknown_items.push("missing_contour_iou".into());
                        None
                    }
                }
            } else {
                None
            };

            // Measure ONLY validation anchors (fit anchors used for registration are excluded).
            for anchor in &view.anchors {
                if anchor.role == AnchorRole::Fit {
                    continue;
                }
                match obs
                    .and_then(|o| o.observed_anchors_px.get(&anchor.id))
                    .and_then(|p| *p)
                {
                    Some(actual_px)
                        if anchor.visible && actual_px.iter().all(|v| v.is_finite()) =>
                    {
                        // canvas_px is a manually placed target. If framing is frozen,
                        // the expected position comes from the image itself.
                        let target = match &view.locked_transform {
                            Some(t) if view.locked => {
                                let [x, y] = anchor.image_px;
                                let (sin, cos) = t.rotation_rad.sin_cos();
                                [
                                    t.tx + t.scale * (x * cos - y * sin),
                                    t.ty + t.scale * (x * sin + y * cos),
                                ]
                            }
                            _ => anchor.canvas_px,
                        };
                        let dx = actual_px[0] - target[0];
                        let dy = actual_px[1] - target[1];
                        let err = dx.hypot(dy);
                        anchor_errors.push(AnchorError {
                            anchor_id: anchor.id.clone(),
                            px_delta: [dx, dy],
                            px_error: err,
                            frame_ratio: err / frame_diag,
                            visible: true,
                        });
                    }
                    _ => {
                        unknown_items.push(format!("unobserved_anchor:{}", anchor.id));
                    }
                }
            }

            let occlusion_checks = obs.map(|o| o.occlusion_checks.clone()).unwrap_or_default();
            for oc in &occlusion_checks {
                if oc.ok.is_none() {
                    unknown_items.push(format!("unknown_occlusion:{}:{}", oc.pair[0], oc.pair[1]));
                }
            }

            let fine_line_breaks = obs
                .filter(|_| !unknown_items.iter().any(|n| n == "unknown_fine_lines"))
                .map(|o| o.fine_line_breaks);
            let round_trip_flicker = obs.map(|o| o.round_trip_flicker).filter(|v| {
                (0.0..=1.0).contains(v) && !unknown_items.iter().any(|n| n == "unknown_round_trip")
            });
            if occlusion_checks.is_empty() {
                unknown_items.push("missing_occlusion_labels".into());
            }
            views.push(DeviationViewReport {
                view_id: view.view_id.clone(),
                role: view.role,
                contour_iou,
                anchor_errors,
                occlusion_checks,
                fine_line_breaks,
                round_trip_flicker,
                unknown_items,
            });
        }

        Ok(Self {
            calibration_revision: cal_rev,
            entity_revision: project.entity_revision.clone(),
            rep: rep.to_owned(),
            action: action.to_owned(),
            time_ms,
            fitting_mode,
            point_budget,
            views,
        })
    }

    /// Mean error across all observed validation anchors (`None` if none observed).
    pub fn mean_anchor_error_px(&self) -> Option<f32> {
        self.mean_anchor_error_for(None)
    }

    pub(crate) fn mean_anchor_error_for(&self, role: Option<CalibrationRole>) -> Option<f32> {
        let mut sum = 0.0f32;
        let mut count = 0usize;
        for v in self
            .views
            .iter()
            .filter(|v| role.is_none_or(|r| v.role == r))
        {
            for a in &v.anchor_errors {
                if a.visible {
                    sum += a.px_error;
                    count += 1;
                }
            }
        }
        if count == 0 {
            return None;
        }
        Some(sum / count as f32)
    }

    /// Returns `true` if any view has a confirmed occlusion regression.
    pub fn has_occlusion_failure(&self) -> bool {
        self.views
            .iter()
            .any(|v| v.occlusion_checks.iter().any(|c| c.ok == Some(false)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calibration::{
        CalibrationAnchor, CalibrationView, FrozenCamera, FrozenRenderSettings, ReferenceImageRef,
    };

    fn sample_project() -> CalibrationProject {
        let camera = FrozenCamera {
            target: [0.0; 3],
            yaw_deg: 0.0,
            pitch_deg: 0.0,
            ortho_height: 40.0,
            size: [100, 100],
            parallax: 0.0,
            pixel_snap: true,
        };
        let render = FrozenRenderSettings {
            lighting: "studio".into(),
            shading: "raw".into(),
            outline: false,
            detail: "full".into(),
            lod_bias: 1.0,
            particle_budget: 50000,
        };
        CalibrationProject {
            schema_version: crate::calibration::CALIBRATION_SCHEMA_VERSION,
            entity_id: "unit".into(),
            entity_revision: "rev1".into(),
            views: BTreeMap::from([
                (
                    "front".into(),
                    CalibrationView {
                        view_id: "front".into(),
                        role: CalibrationRole::Fit,
                        yaw_deg: 0.0,
                        time_ms: 0,
                        camera: camera.clone(),
                        render: render.clone(),
                        reference: Some(ReferenceImageRef {
                            content_id: "0123456789abcdef".into(),
                            path_hint: Some("ref-front.png".into()),
                            license_scope: "mit".into(),
                            natural_size: [100, 100],
                            crop_rect: [0, 0, 100, 100],
                        }),
                        anchors: vec![
                            CalibrationAnchor {
                                id: "fit_a".into(),
                                role: AnchorRole::Fit,
                                image_px: [10.0, 10.0],
                                canvas_px: [10.0, 10.0],
                                visible: true,
                            },
                            CalibrationAnchor {
                                id: "val_b".into(),
                                role: AnchorRole::Validation,
                                image_px: [50.0, 50.0],
                                canvas_px: [50.0, 50.0],
                                visible: true,
                            },
                        ],
                        locked_transform: None,
                        locked: false,
                    },
                ),
                (
                    "holdout_45".into(),
                    CalibrationView {
                        view_id: "holdout_45".into(),
                        role: CalibrationRole::Holdout,
                        yaw_deg: 45.0,
                        time_ms: 500,
                        camera,
                        render,
                        reference: None,
                        anchors: vec![CalibrationAnchor {
                            id: "val_h".into(),
                            role: AnchorRole::Validation,
                            image_px: [40.0, 40.0],
                            canvas_px: [40.0, 40.0],
                            visible: true,
                        }],
                        locked_transform: None,
                        locked: false,
                    },
                ),
            ]),
        }
    }

    #[test]
    fn fitting_mode_excludes_holdout_and_records_known_offset_and_unknowns() {
        let project = sample_project();
        let mut obs = BTreeMap::new();
        obs.insert(
            "front".into(),
            ObservedViewMeasurement {
                contour_iou: Some(0.85),
                observed_anchors_px: BTreeMap::from([("val_b".into(), Some([53.0, 54.0]))]),
                occlusion_checks: vec![],
                fine_line_breaks: 1,
                round_trip_flicker: 0.01,
                notes: vec![],
            },
        );
        let fit_rep =
            DeviationReport::compute(&project, "solid", "turn", 0, true, 50000, &obs).unwrap();
        assert_eq!(fit_rep.views.len(), 1);
        assert_eq!(fit_rep.views[0].view_id, "front");
        let ae = &fit_rep.views[0].anchor_errors;
        assert_eq!(ae.len(), 1);
        assert_eq!(ae[0].px_delta, [3.0, 4.0]);
        assert!((ae[0].px_error - 5.0).abs() < 1e-4);

        let verify_rep =
            DeviationReport::compute(&project, "solid", "turn", 0, false, 50000, &obs).unwrap();
        assert_eq!(verify_rep.views.len(), 2);
        assert!(verify_rep.views[1]
            .unknown_items
            .iter()
            .any(|u| u == "missing_reference_image"));
        assert!(verify_rep.views[1]
            .unknown_items
            .iter()
            .any(|u| u == "unobserved_anchor:val_h"));
    }

    #[test]
    fn validation_uses_registered_image_and_unknown_metrics_do_not_imply_zero() {
        let mut project = sample_project();
        let view = project.views.get_mut("holdout_45").unwrap();
        view.locked = true;
        view.locked_transform = Some(crate::calibration::LockedTransform {
            tx: 2.0,
            ty: 1.0,
            scale: 0.5,
            rotation_rad: 0.0,
        });
        view.reference = Some(ReferenceImageRef {
            content_id: "0123456789abcdef".into(),
            path_hint: None,
            license_scope: "test".into(),
            natural_size: [100, 100],
            crop_rect: [0, 0, 80, 60],
        });
        // The original art is at [40,40], mapped to [22,21]. A manually moved
        // canvas handle must not be able to erase a +3,+4 pixel residual.
        view.anchors[0].canvas_px = [25., 25.];
        let obs = BTreeMap::from([(
            "holdout_45".into(),
            ObservedViewMeasurement {
                observed_anchors_px: BTreeMap::from([("val_h".into(), Some([25., 25.]))]),
                notes: vec!["unknown_fine_lines".into(), "unknown_round_trip".into()],
                ..Default::default()
            },
        )]);
        let report =
            DeviationReport::compute(&project, "solid", "turn", 0, false, 50000, &obs).unwrap();
        let view = &report.views[1];
        assert_eq!(view.anchor_errors[0].px_delta, [3., 4.]);
        assert_eq!(view.anchor_errors[0].px_error, 5.);
        assert_eq!(view.anchor_errors[0].frame_ratio, 0.1);
        assert!(view.fine_line_breaks.is_none() && view.round_trip_flicker.is_none());
        assert!(report.views[0].round_trip_flicker.is_none());
        project.views.get_mut("holdout_45").unwrap().anchors[0].role = AnchorRole::Fit;
        assert!(project.validate().is_err());
    }
}
