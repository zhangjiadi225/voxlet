//! Local evidence binds the image to what was actually played and drawn.
//! A caller still owns visual assessment and supplies the reviewer's name.
use super::files::path;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, path::Path};
use voxlet_compiler::{media::storage, pipelines::surface::probes::Detail};
use voxlet_format::fnv1a_64;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Review {
    pub reviewer: String,
    pub images: BTreeMap<String, Vec<ImageProof>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub calibration_revision: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Allocation {
    pub actor: String,
    pub asset: String,
    pub total: u32,
    pub desired: u32,
    pub drawn: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sample_interval: Option<[u32; 2]>,
    pub radius_multiplier: f32,
    pub compute: bool,
    pub point_list: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Capture {
    pub actor: String,
    pub requested_clip: String,
    pub actual_clip: String,
    pub time_ms: u64,
    pub view_rad: [f32; 2],
    pub target: [f32; 3],
    pub ortho_height: f32,
    pub size: [u32; 2],
    pub detail: Option<Detail>,
    pub budget: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_particle_draws: Option<usize>,
    pub allocations: Vec<Allocation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub calibration_revision: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variant_basis: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub active_params: BTreeMap<String, f32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImageProof {
    pub artifact: String,
    pub path: String,
    pub image_id: String,
    // Older archived reviews and non-playback previews carry just an image.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub capture: Option<Capture>,
}

impl ImageProof {
    pub fn file_path(
        artifact: &str,
        image_id: &str,
        capture: Option<&Capture>,
    ) -> Result<String, String> {
        let suffix = if let Some(c) = capture {
            let bytes = serde_json::to_vec(c).map_err(|e| e.to_string())?;
            format!("-{:016x}", fnv1a_64(&bytes))
        } else {
            String::new()
        };
        Ok(format!("reviews/{artifact}/{image_id}{suffix}.png"))
    }
}

impl Review {
    /// A generic policy view cannot stand in for a calibrated capture. At
    /// acceptance, require the frozen views (including holdouts) and the
    /// original local artwork that was measured, even after an offline move.
    pub(super) fn verify_calibration(
        &self,
        root: &Path,
        project: &super::CalibrationProject,
        report: &crate::scene::measure::DeviationReport,
    ) -> Result<(), String> {
        let images = self
            .images
            .get(&report.rep)
            .ok_or("missing calibration images")?;
        let mut checked = BTreeMap::new();
        for (id, view) in &project.views {
            let cam = &view.camera;
            if !images.iter().filter_map(|p| p.capture.as_ref()).any(|c| {
                c.view_id.as_ref() == Some(id)
                    && c.requested_clip == report.action
                    && c.time_ms == u64::from(view.time_ms)
                    && c.target == cam.target
                    && c.ortho_height == cam.ortho_height
                    && c.size == cam.size
                    && (c.view_rad[0] - cam.yaw_deg.to_radians()).abs() < 1e-5
                    && (c.view_rad[1] - cam.pitch_deg.to_radians()).abs() < 1e-5
                    && c.budget == view.render.particle_budget
                    && matches!(
                        (c.detail, view.render.detail.as_str()),
                        (Some(Detail::Full), "full") | (Some(Detail::Coarse), "coarse")
                    )
            }) {
                return Err(format!("{id}: missing calibrated capture"));
            }
            let reference = view.reference.as_ref().ok_or("missing reference image")?;
            let file = reference
                .path_hint
                .as_deref()
                .ok_or("missing reference path")?;
            if let std::collections::btree_map::Entry::Vacant(entry) = checked.entry(file) {
                let bytes = fs::read(path(root, file)?).map_err(|e| format!("{id}: {e}"))?;
                entry.insert(format!("{:016x}", fnv1a_64(&bytes)));
            }
            if checked[file] != reference.content_id {
                return Err(format!("{id}: changed calibration reference"));
            }
        }
        Ok(())
    }

    pub(super) fn verify(&self, root: &Path, snapshot: &super::Snapshot) -> Result<(), String> {
        let report = &snapshot.report;
        if self.reviewer.trim().is_empty() || self.images.keys().ne(report.artifacts.keys()) {
            return Err("need a reviewer and evidence for every representation".into());
        }
        for (rep, frames) in &self.images {
            if frames.is_empty() {
                return Err(format!("{rep}: missing image evidence"));
            }
            // The checked artifact owns the mapping, even for playback-only archives.
            // Seek the entity actor directly once per capture, without replaying old ticks.
            let mut sim = if snapshot.build.schema_version
                >= voxlet_compiler::entity::DRIVER_VERSION
                && frames.iter().any(|img| img.capture.is_some())
            {
                let product = super::load_product(root, &snapshot.build.representations[rep])?;
                Some(voxlet_sim::VoxletSimulation::new(product.bundle))
            } else {
                None
            };
            for img in frames {
                let file = path(root, &img.path)?;
                if img.artifact != report.artifacts[rep]
                    || img.path
                        != ImageProof::file_path(
                            &img.artifact,
                            &img.image_id,
                            img.capture.as_ref(),
                        )?
                {
                    return Err(format!(
                        "{rep}: image or playback evidence from another capture"
                    ));
                }
                let bytes = fs::read(&file).map_err(|e| e.to_string())?;
                if !bytes.starts_with(b"\x89PNG\r\n\x1a\n")
                    || img.image_id != format!("{:016x}", fnv1a_64(&bytes))
                {
                    return Err(format!("{rep}: missing or changed PNG"));
                }
                let pixels = storage::load_rgba8(&file).map_err(|e| e.to_string())?;
                if let Some(c) = &img.capture {
                    let matches_clip = if let Some(sim) = &mut sim {
                        sim.seek_actor_time_ms(&c.actor, &c.requested_clip, c.time_ms)?;
                        sim.camera.yaw_rad = c.view_rad[0];
                        sim.camera.pitch_rad = c.view_rad[1];
                        let observed = sim.step_observed(0.);
                        let pose = observed.actor(&c.actor)?;
                        !pose.transitioning
                            && sim.matches_action(pose, &c.requested_clip, c.view_rad[0])
                            && pose.resolved.as_ref() == Some(&c.actual_clip)
                            && pose.variant_basis == c.variant_basis
                    } else {
                        c.requested_clip == c.actual_clip && c.variant_basis.is_none()
                    };
                    if c.calibration_revision != self.calibration_revision
                        || !matches_clip
                        || c.size != [pixels.width(), pixels.height()]
                        || c.expected_particle_draws
                            .is_some_and(|count| c.allocations.len() > count)
                        || c.allocations.iter().any(|d| {
                            d.drawn > d.desired
                                || d.desired > d.total
                                || d.sample_interval.is_some_and(|[start, end]| {
                                    start >= d.drawn || d.drawn >= end || end > d.desired
                                })
                        })
                        || c.allocations
                            .iter()
                            .map(|d| u64::from(d.drawn))
                            .sum::<u64>()
                            > u64::from(c.budget)
                    {
                        return Err(format!("{rep}: invalid draw evidence"));
                    }
                }
            }
        }
        Ok(())
    }
}

impl super::Snapshot {
    pub(super) fn approve(
        &mut self,
        root: &Path,
        policy: &crate::guard::Policy,
        review: Option<Review>,
    ) -> Result<(), String> {
        if policy.needs_review() && review.is_none() {
            return Err("image review is pending. Render the candidate for every representation and inspect the images. Only an authorized reviewer may submit the returned review object with reviewer filled in. Keep review.images keyed by representation.".into());
        }
        if let Some(evidence) = &review {
            if evidence.calibration_revision != self.calibration_revision {
                return Err("review calibration_revision does not match snapshot".into());
            }
            if evidence
                .images
                .values()
                .flatten()
                .any(|p| p.capture.is_none())
            {
                return Err("new reviews require a playback capture".into());
            }
            for (id, goal) in &policy.views {
                if !evidence.images.get(&goal.rep).is_some_and(|images| {
                    images.iter().any(|image| {
                        image.capture.as_ref().is_some_and(|c| {
                            c.requested_clip == goal.action
                                && c.time_ms == u64::from(goal.time_ms)
                                && c.size == goal.size
                                && c.view_rad
                                    .iter()
                                    .zip(goal.view_deg)
                                    .all(|(r, d)| (*r - d.to_radians()).abs() < 1e-5)
                                && (!goal.full_detail
                                    || (c.expected_particle_draws == Some(c.allocations.len())
                                        && c.allocations.iter().all(|d| d.drawn == d.total)))
                        })
                    })
                }) {
                    return Err(format!(
                        "{id}: missing required view for {}/{} at {} ms",
                        goal.rep, goal.action, goal.time_ms
                    ));
                }
            }
        }
        self.review = review;
        self.approved = self.report.passed();
        self.verify(root)
    }
}
