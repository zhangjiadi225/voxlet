//! Authored beats address drawings and existing rules. Independent pose keys
//! and inspection times never acquire beat numbers by their position in a list.
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use voxlet_compiler::entity::{Action, Document, Representation, REST};
use voxlet_compiler::pipelines::sprite::parts::FrameMap;

#[derive(Debug, Serialize)]
pub struct SampleTime {
    pub time_ms: u32,
    #[serde(flatten)]
    pub origin: SampleOrigin,
}

impl SampleTime {
    pub(crate) fn check_pose_drawing(
        &mut self,
        doc: &Document,
        pose: &voxlet_sim::observation::ActorPose,
        map: &FrameMap,
    ) -> Result<(), String> {
        self.check_drawing(
            doc,
            &pose.requested,
            pose.resolved.as_deref().ok_or("unresolved clip")?,
            pose.progress,
            map,
        )
    }

    pub(crate) fn check_drawing(
        &mut self,
        doc: &Document,
        name: &str,
        actual: &str,
        progress: f32,
        map: &FrameMap,
    ) -> Result<(), String> {
        // Replay verified the sector. Keep source keys on the logical clock,
        // but verify the displayed drawing against the variant's own key times.
        if actual != name {
            let variant = doc.actions.get(actual).ok_or("missing variant action")?;
            let duration = f64::from(variant.duration_ms());
            self.origin.sampled_beat = variant
                .beats_ms
                .partition_point(|&t| (f64::from(t) / duration) as f32 <= progress)
                .saturating_sub(1);
        }
        if map.action != actual || map.beat != self.origin.sampled_beat {
            return Err(format!(
                "{name} at {} ms: unexpected displayed drawing",
                self.time_ms
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Serialize)]
pub struct SampleOrigin {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub beat: Option<usize>,
    /// The drawing held at this instant. A loop's terminal key displays beat zero.
    pub sampled_beat: usize,
    pub source_keys: Vec<String>,
    pub extra: bool,
}

pub(crate) struct Schedule<'a> {
    action: Option<&'a Action>,
    aligned: BTreeSet<&'a str>,
    independent: BTreeMap<u32, Vec<&'a str>>,
}

impl<'a> Schedule<'a> {
    pub fn new<'s>(
        doc: &'a Document,
        rep: &str,
        name: &str,
        subjects: impl IntoIterator<Item = &'s str>,
    ) -> Result<Self, String> {
        let mut schedule = Self {
            action: None,
            aligned: BTreeSet::new(),
            independent: BTreeMap::new(),
        };
        if name == REST {
            return Ok(schedule);
        }
        let action = doc
            .actions
            .get(name)
            .ok_or_else(|| format!("missing action {name}"))?;
        schedule.action = Some(action);
        let mut drivers = BTreeSet::new();
        for subject in subjects {
            let mut next = Some(subject);
            while let Some(id) = next {
                let (part, node) = doc.parts.get_key_value(id).ok_or("missing observed part")?;
                if !drivers.insert(part.as_str()) {
                    break;
                }
                next = node.parent.as_deref();
            }
        }
        if let Some(Representation::Pixels(art)) = doc.representations.get(rep) {
            for layer in &art.layers {
                if drivers.contains(layer.part.as_str()) && layer.keys.contains_key(name) {
                    schedule.aligned.insert(&layer.part);
                }
            }
        }
        for part in drivers {
            if let Some(track) = action.track(rep, part) {
                for ms in track.times() {
                    schedule.independent.entry(ms).or_default().push(part);
                }
            } else if action.angles_deg.contains_key(part) {
                schedule.aligned.insert(part);
            }
        }
        Ok(schedule)
    }

    pub fn at(&self, time_ms: u32) -> SampleTime {
        let beats = self.action.map_or(&[0][..], |a| a.beats_ms.as_slice());
        let duration = *beats.last().unwrap_or(&0);
        let source_time = if time_ms > duration && self.action.is_some_and(|a| a.looped) {
            time_ms % duration
        } else {
            time_ms
        };
        let index = beats
            .partition_point(|&t| t <= source_time)
            .saturating_sub(1);
        let beat = (beats[index] == source_time).then_some(index);
        let sampled_beat = self.action.map_or(index, |a| a.sampled_beat(index));
        let mut keys = BTreeSet::new();
        if beat.is_some() {
            keys.extend(self.aligned.iter().copied());
        }
        if let Some(parts) = self.independent.get(&source_time) {
            keys.extend(parts.iter().copied());
        }
        SampleTime {
            time_ms,
            origin: SampleOrigin {
                beat,
                sampled_beat,
                extra: beat.is_none() && keys.is_empty(),
                source_keys: keys.into_iter().map(str::to_owned).collect(),
            },
        }
    }

    pub fn times(&self, bounds: &[u32], extra: &[u32]) -> Result<Vec<u32>, String> {
        let Some(action) = self.action else {
            return Ok(vec![0]);
        };
        // A legacy goal is defined over the supplied beats. In particular, its
        // motion window bounds must still be present in that list.
        if self.independent.is_empty() {
            return Ok(action.beats_ms.clone());
        }
        let duration = action.duration_ms();
        if bounds.iter().chain(extra).any(|&ms| ms > duration) {
            return Err("inspection window exceeds the action duration".into());
        }
        let mut times: BTreeSet<u32> = action.beats_ms.iter().copied().collect();
        times.extend(self.independent.keys().copied());
        times.extend(bounds.iter().copied());
        // Check the interior of each interval, including either side of
        // each independently authored turning point.
        let middle: Vec<_> = times
            .iter()
            .zip(times.iter().skip(1))
            .map(|(&a, &b)| a + (b - a) / 2)
            .collect();
        times.extend(middle);
        if action.looped {
            times.extend([1, duration - 1]);
        }
        // A supplemental check must not displace an existing midpoint.
        times.extend(extra.iter().copied());
        Ok(times.into_iter().collect())
    }

    pub fn samples(&self, extra: &[u32]) -> Result<Vec<SampleTime>, String> {
        Ok(self
            .times(&[], extra)?
            .into_iter()
            .map(|t| self.at(t))
            .collect())
    }
}
