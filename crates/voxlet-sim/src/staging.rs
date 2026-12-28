//! Resolve staging once per logical snapshot. Alternate camera views share the
//! same progress and light values, even if they cull different actors.
use crate::VoxletSimulation;
use std::collections::HashMap;
use voxlet_format::staging::{LightKey, Staging, SurfaceKey, SurfaceTrack};

#[derive(Debug, Clone, Default)]
pub struct StagedFrame {
    pub lighting: Option<LightKey>,
    /// (actor index, binding index) -> (track index, sample)
    pub surfaces: HashMap<(u32, u32), (usize, SurfaceKey)>,
}

fn interval<T>(keys: &[T], time: u32, ms: impl Fn(&T) -> u32) -> Option<(&T, &T, f32)> {
    if keys.is_empty() {
        return None;
    }
    let next = keys.partition_point(|k| ms(k) <= time);
    let a = &keys[next.saturating_sub(1)];
    let b = &keys[next.min(keys.len() - 1)];
    let t = time.saturating_sub(ms(a)) as f32 / (ms(b) - ms(a)).max(1) as f32;
    Some((a, b, t.min(1.0)))
}

fn mix(a: f32, b: f32, t: f32) -> f32 {
    a * (1.0 - t) + b * t
}

fn sample_surface(track: &SurfaceTrack, ms: u32, param: Option<f32>) -> SurfaceKey {
    let mut key = if let Some((a, b, t)) = interval(&track.keys, ms, |k| k.ms) {
        SurfaceKey {
            ms,
            progress: mix(a.progress, b.progress, t),
            emission: mix(a.emission, b.emission, t),
            flow: mix(a.flow, b.flow, t),
            glow: mix(a.glow, b.glow, t),
        }
    } else {
        SurfaceKey {
            ms,
            progress: 1.,
            emission: 0.,
            flow: 0.,
            glow: 0.,
        }
    };
    if let Some(value) = param {
        key.progress = value.clamp(0., 1.);
    }
    key
}

fn scene_ms(stage: &Staging, time_ms: u64) -> u32 {
    if stage.duration_ms == 0 {
        time_ms.min(u32::MAX as u64) as u32
    } else {
        (time_ms % u64::from(stage.duration_ms)) as u32
    }
}

impl VoxletSimulation {
    pub(crate) fn sample_staging(
        &self,
        links: &crate::interactions::Frame<'_>,
    ) -> Option<StagedFrame> {
        let stage = self.bundle.environment.staging.as_ref()?;
        let ms = scene_ms(stage, self.time_ms);
        let lighting = interval(&stage.lighting, ms, |k| k.ms).map(|(a, b, t)| LightKey {
            ms,
            night: mix(a.night, b.night, t),
            intensity: mix(a.intensity, b.intensity, t),
        });
        // A single pose can drive many strokes. Resolve it once for this snapshot
        // so a seek, override or roster change always gets fresh values.
        let mut params = HashMap::new();
        let mut surfaces = HashMap::with_capacity(stage.surfaces.len());
        for (i, track) in stage.surfaces.iter().enumerate() {
            // A runtime despawn detaches a track until the same ID returns.
            let Some(&actor) = self.actor_lookup.get(&track.actor) else {
                continue;
            };
            let Some(&ri) = self.rig_lookup.get(&self.bundle.actors[actor].rig_id) else {
                continue;
            };
            let rig = &self.bundle.rigs[ri];
            let live = track.param.as_ref().and_then(|id| {
                links
                    .params(actor)
                    .unwrap_or_else(|| {
                        params
                            .entry(actor)
                            .or_insert_with(|| self.base_actor_params(&track.actor))
                    })
                    .iter()
                    .find(|p| &p.id == id)
                    .map(|p| p.value)
            });
            let key = sample_surface(track, ms, live);
            for &(index, _) in &self.compiled_rigs[ri].bindings {
                let binding = &self.bundle.surfel_bindings[index];
                let Some(&asset) = self.surfel_lookup.get(&binding.surfel_id) else {
                    continue;
                };
                if track.matches(binding, rig, &self.bundle.surfels[asset]) {
                    surfaces.insert((actor as u32, index as u32), (i, key));
                }
            }
        }
        Some(StagedFrame { lighting, surfaces })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use voxlet_format::staging::Reveal;

    #[test]
    fn seek_reverses_and_parameters_only_drive_reveal() {
        let key = |ms, progress| SurfaceKey {
            ms,
            progress,
            emission: progress,
            flow: progress * 2.,
            glow: progress * 0.5,
        };
        let track = SurfaceTrack {
            actor: "actor".into(),
            part: None,
            param: None,
            trail: 0.1,
            reveal: Reveal::Noise { seed: 3 },
            keys: vec![key(100, 0.), key(200, 1.), key(400, 0.)],
        };
        assert_eq!(sample_surface(&track, 0, None), key(0, 0.));
        assert_eq!(sample_surface(&track, 300, None), key(300, 0.5));
        assert_eq!(sample_surface(&track, 150, None), key(150, 0.5));
        assert_eq!(sample_surface(&track, 600, None), key(600, 0.));
        let live = sample_surface(&track, 150, Some(1.1));
        assert_eq!(live.progress, 1.);
        assert_eq!(live.flow, 1.);
        let stage = Staging {
            duration_ms: 400,
            ..Default::default()
        };
        assert_eq!(scene_ms(&stage, 550), 150);
        assert_eq!(scene_ms(&Staging::default(), u64::MAX), u32::MAX);
    }
}
