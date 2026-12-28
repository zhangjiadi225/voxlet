//! Incoming segment controls live in the source. Bake into v6's ordinary
//! transform samples so playback, picking, previews and exports share one path.
use super::{AngleKey, JointTrack, TrsKey};
use glam::{Quat, Vec3};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(untagged)]
pub enum TimingCurve {
    Preset(Preset),
    Bezier([f32; 4]),
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Preset {
    EaseIn,
    EaseOut,
    EaseInOut,
}

impl TimingCurve {
    pub(super) fn at(self, x: f32) -> f32 {
        let [x1, y1, x2, y2] = match self {
            Self::Preset(Preset::EaseIn) => [0.42, 0., 1., 1.],
            Self::Preset(Preset::EaseOut) => [0., 0., 0.58, 1.],
            Self::Preset(Preset::EaseInOut) => [0.42, 0., 0.58, 1.],
            Self::Bezier(p) => p,
        };
        voxlet_format::eval_cubic_bezier(x1, y1, x2, y2, x)
    }
    fn check(self) -> Result<(), String> {
        if let Self::Bezier(p) = self {
            if p.iter().any(|v| !(0.0..=1.0).contains(v)) {
                return Err("motion control coordinates must lie in [0, 1]".into());
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct MotionPath {
    /// Absolute control points in the same local coordinates as translation.
    pub controls: [[f32; 3]; 2],
    #[serde(default)]
    pub orient: bool,
}

impl MotionPath {
    fn sample(self, start: Vec3, end: Vec3, u: f32) -> Result<(Vec3, Quat), String> {
        let [a, b] = self.controls.map(Vec3::from);
        if !a.is_finite() || !b.is_finite() {
            return Err("non-finite path control".into());
        }
        let mid = a.lerp(b, u);
        let left = start.lerp(a, u).lerp(mid, u);
        let right = mid.lerp(b.lerp(end, u), u);
        let rotation = if self.orient {
            let dir = (right - left)
                .try_normalize()
                .ok_or("cannot follow a path with a zero tangent")?;
            // Local +X points forward, with roll controlled by the authored rotation.
            Quat::from_rotation_z(dir.y.atan2(dir.x))
                * Quat::from_rotation_y(-dir.z.clamp(-1., 1.).asin())
        } else {
            Quat::IDENTITY
        };
        Ok((left.lerp(right, u), rotation))
    }
}

// Subdivide only shaped intervals. At most one sample per integral millisecond,
// with 64 slices of the normalized curve regardless of the clip's wall duration.
fn samples(start: u32, end: u32, shaped: bool) -> impl Iterator<Item = (u32, f32)> {
    let duration = end - start;
    let slices = if shaped { duration.min(64) } else { 1 };
    (1..=slices).map(move |i| {
        let elapsed = (u64::from(i) * u64::from(duration) / u64::from(slices)) as u32;
        (start + elapsed, elapsed as f32 / duration as f32)
    })
}

impl JointTrack {
    pub(crate) fn baked(&self) -> Result<Option<Self>, String> {
        let budget = voxlet_format::VoxletLimits::default().max_uncompressed_bytes / 128;
        match self {
            Self::Angle { keys } => {
                if !keys.iter().any(|k| k.ease.is_some()) {
                    return Ok(None);
                }
                if keys[0].ease.is_some() {
                    return Err("first key has no incoming segment".into());
                }
                let mut out = vec![keys[0]];
                for pair in keys.windows(2) {
                    let (a, b) = (pair[0], pair[1]);
                    if let Some(ease) = b.ease {
                        ease.check()?;
                    }
                    for (ms, t) in samples(a.ms, b.ms, b.ease.is_some()) {
                        if out.len() >= budget {
                            return Err("curve exceeds motion budget".into());
                        }
                        let u = b.ease.map_or(t, |e| e.at(t));
                        out.push(AngleKey {
                            ms,
                            deg: if ms == b.ms {
                                b.deg
                            } else {
                                a.deg + (b.deg - a.deg) * u
                            },
                            ease: None,
                        });
                    }
                }
                Ok(Some(Self::Angle { keys: out }))
            }
            Self::Trs { keys } => {
                if !keys.iter().any(|k| k.ease.is_some() || k.path.is_some()) {
                    return Ok(None);
                }
                if keys[0].ease.is_some() || keys[0].path.is_some() {
                    return Err("first key has no incoming segment".into());
                }
                let mut out = vec![keys[0]];
                let mut hold_from = 0;
                for pair in keys.windows(2) {
                    let (a, b) = (pair[0], pair[1]);
                    if let Some(ease) = b.ease {
                        ease.check()?;
                    }
                    // Delayed starts and early finishes hold the evaluated pose,
                    // including the rotation supplied by a neighbouring tangent.
                    if b.path.is_none()
                        && a.translation == b.translation
                        && a.rotation_quat == b.rotation_quat
                        && a.scale == b.scale
                    {
                        if out.len() >= budget {
                            return Err("curve exceeds motion budget".into());
                        }
                        out.push(TrsKey {
                            ms: b.ms,
                            ..*out.last().unwrap()
                        });
                        continue;
                    }
                    let start = Vec3::from(a.translation);
                    let end = Vec3::from(b.translation);
                    let rot = |k: TrsKey| Quat::from_array(k.rotation_quat).normalize();
                    if let Some(path) = b.path.filter(|p| p.orient) {
                        let (_, q) = path.sample(start, end, 0.)?;
                        let facing = (q * rot(a)).normalize().to_array();
                        for held in &mut out[hold_from..] {
                            held.rotation_quat = facing;
                        }
                    }
                    for (ms, t) in samples(a.ms, b.ms, b.ease.is_some() || b.path.is_some()) {
                        if out.len() >= budget {
                            return Err("curve exceeds motion budget".into());
                        }
                        let u = b.ease.map_or(t, |e| e.at(t));
                        let (pos, orient) = match b.path {
                            Some(path) => path.sample(start, end, u)?,
                            None => (start.lerp(end, u), Quat::IDENTITY),
                        };
                        let scale = Vec3::from(a.scale).lerp(Vec3::from(b.scale), u);
                        out.push(TrsKey {
                            ms,
                            translation: if ms == b.ms {
                                b.translation
                            } else {
                                pos.to_array()
                            },
                            rotation_quat: (orient * rot(a).slerp(rot(b), u))
                                .normalize()
                                .to_array(),
                            scale: if ms == b.ms {
                                b.scale
                            } else {
                                scale.to_array()
                            },
                            ease: None,
                            path: None,
                        });
                    }
                    hold_from = out.len() - 1;
                }
                Ok(Some(Self::Trs { keys: out }))
            }
        }
    }
}
