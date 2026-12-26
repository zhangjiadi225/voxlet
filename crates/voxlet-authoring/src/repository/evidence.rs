//! Local evidence binds the image to what was actually played and drawn.
//! A caller still owns visual assessment and supplies the reviewer's name.
use super::files::path;
use crate::guard::Report;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, path::Path};
use voxlet_compiler::{media::storage, pipelines::surface::probes::Detail};
use voxlet_format::fnv1a_64;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Review {
    pub reviewer: String,
    pub images: BTreeMap<String, Vec<ImageProof>>,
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
    pub(super) fn verify(&self, root: &Path, report: &Report) -> Result<(), String> {
        if self.reviewer.trim().is_empty() || self.images.keys().ne(report.artifacts.keys()) {
            return Err("need a reviewer and evidence for every representation".into());
        }
        for (rep, frames) in &self.images {
            if frames.is_empty() {
                return Err(format!("{rep}: missing image evidence"));
            }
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
                    if c.requested_clip != c.actual_clip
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
            return Err("image review is pending".into());
        }
        if let Some(evidence) = &review {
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
                            c.actual_clip == goal.action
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
