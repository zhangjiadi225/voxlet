use super::{locate, Location, Marker, Product, Replay, SampleOrigin, Schedule};
use glam::Vec3;
use serde::{Deserialize, Serialize};
use voxlet_compiler::entity::{Document, REST};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MotionGoal {
    pub action: String,
    pub moving: Marker,
    pub reference: Marker,
    pub window_ms: [u32; 2],
    /// Measured in the reference part's axes. Its positive side must move first.
    pub axis: [f32; 3],
    pub min_excursion: f32,
    pub cycles: u32,
    pub return_tolerance: f32,
}

#[derive(Debug, Serialize)]
pub struct Sample {
    pub time_ms: u32,
    #[serde(flatten)]
    pub origin: Option<SampleOrigin>,
    pub clip: String,
    pub progress: f32,
    pub relative: [f32; 3],
    pub moving: Location,
    pub reference: Location,
}

#[derive(Debug, Serialize)]
pub struct MotionReport {
    pub passed: bool,
    pub cycles: u32,
    pub return_error: f32,
    pub samples: Vec<Sample>,
    pub failures: Vec<String>,
}

impl MotionGoal {
    pub(crate) fn measure_action(
        &self,
        doc: &Document,
        rep: &str,
        product: &Product,
        actor: &str,
        extra: &[u32],
    ) -> Result<MotionReport, String> {
        let schedule = Schedule::new(
            doc,
            rep,
            &self.action,
            [self.moving.part.as_str(), self.reference.part.as_str()],
        )?;
        let mut result = self.measure(product, actor, &schedule.times(&self.window_ms, extra)?)?;
        for sample in &mut result.samples {
            let mut at = schedule.at(sample.time_ms);
            if let voxlet_compiler::entity::SourceMap::Pixels { frames } = &product.locations {
                at.check_drawing(
                    doc,
                    &self.action,
                    &sample.clip,
                    sample.progress,
                    &frames[sample.moving.frame.ok_or("missing card frame")?],
                )?;
            }
            sample.origin = Some(at.origin);
        }
        Ok(result)
    }

    /// Evaluate real draws at the supplied times. This is sampled evidence, not
    /// an assertion about every instant between keys.
    pub fn measure(
        &self,
        product: &Product,
        actor: &str,
        times: &[u32],
    ) -> Result<MotionReport, String> {
        let axis = Vec3::from(self.axis)
            .try_normalize()
            .ok_or("invalid observation axis")?;
        let [start, end] = self.window_ms;
        if self.cycles == 0 {
            return Err("motion requires cycles >= 1 (positive then negative excursion about the window start). Use trace for one-way travel or a lasting pose change".into());
        }
        if !self.min_excursion.is_finite()
            || !self.return_tolerance.is_finite()
            || self.min_excursion <= 0.
            || self.return_tolerance < 0.
            || self.return_tolerance >= self.min_excursion
        {
            return Err("motion requires 0 <= return_tolerance < min_excursion".into());
        }
        if start >= end
            || !times.contains(&start)
            || !times.contains(&end)
            || times.first() != Some(&0)
            || times.windows(2).any(|p| p[0] >= p[1])
            || self.moving.part == self.reference.part
        {
            return Err("motion requires distinct parts and increasing samples including 0 and both window bounds".into());
        }
        let mut replay = Replay::new(&product.bundle);
        replay.play(actor, REST)?;
        let rest = replay.at(0)?;
        let pose = rest.actor(actor)?;
        let home = locate(
            &product.bundle,
            &product.locations,
            &rest,
            pose,
            &self.moving,
        )?;
        let home_body = home.actor_position(pose);
        let mut failures = Vec::new();
        let mut samples = Vec::with_capacity(times.len());
        replay.play(actor, &self.action)?;
        let mut error = 0.;
        let mut events = Vec::new();
        let mut baseline = 0.;
        let mut last_side = 0;
        let mut first_pixels = None;
        let mut pixels_changed = false;
        let mut restored = true;
        for &time in times {
            let frame = replay.at(time)?;
            let pose = frame.actor(actor)?;
            let clip = pose.resolved.as_ref().ok_or("unresolved clip")?;
            let (moving, reference) =
                if let voxlet_compiler::entity::SourceMap::Pixels { frames } = &product.locations {
                    let pixels = super::pixel_frame(&product.bundle, frames, &frame, pose)?;
                    let pair = (
                        pixels.locate(&self.moving)?,
                        pixels.locate(&self.reference)?,
                    );
                    if (start..=end).contains(&time) && !pixels_changed {
                        if let Some(first) = &first_pixels {
                            pixels_changed = pixels.changed(first, &self.moving.part)?;
                        } else {
                            first_pixels = Some(pixels);
                        }
                    }
                    pair
                } else {
                    let at = |m| locate(&product.bundle, &product.locations, &frame, pose, m);
                    (at(&self.moving)?, at(&self.reference)?)
                };
            let relative = moving.relative_to(&reference);
            if !relative.is_finite() {
                return Err("non-finite marker measurement".into());
            }
            if moving.visible_pixels == Some(0) || moving.bound_particles == Some(0) {
                failures.push(format!(
                    "{} has no visible pixels or attached particles at {time} ms",
                    self.moving.part
                ));
            }
            if (start..=end).contains(&time) {
                let projection = relative.dot(axis);
                if time == start {
                    baseline = projection;
                }
                let x = projection - baseline;
                let side = if x >= self.min_excursion {
                    1
                } else if x <= -self.min_excursion {
                    -1
                } else {
                    0
                };
                if side != 0 && side != last_side {
                    events.push(side);
                    last_side = side;
                }
                if time == end && x.abs() > self.return_tolerance {
                    failures.push(format!("unfinished excursion at {end} ms"));
                }
            }
            error = home_body.distance(moving.actor_position(pose));
            restored = home.image_id == moving.image_id;
            samples.push(Sample {
                time_ms: time,
                origin: None,
                clip: clip.clone(),
                progress: pose.progress,
                relative: relative.to_array(),
                moving,
                reference,
            });
        }
        let cycles = events
            .as_chunks::<2>()
            .0
            .iter()
            .filter(|pair| **pair == [1, -1])
            .count() as u32;
        if events.len() != 2usize.saturating_mul(self.cycles as usize) || cycles != self.cycles {
            failures.push(format!(
                "observed {cycles} of {} cycles in the requested direction",
                self.cycles
            ));
        }
        if home.image_id.is_some() && !pixels_changed {
            failures.push("displayed pixels of the moving part stayed still".into());
        }
        if !restored || error > self.return_tolerance {
            failures.push("final pose differs from rest".into());
        }
        Ok(MotionReport {
            passed: failures.is_empty(),
            cycles,
            return_error: error,
            samples,
            failures,
        })
    }
}
