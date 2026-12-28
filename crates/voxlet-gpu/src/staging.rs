//! Keep immutable mask samples and path arcs at the start of the existing
//! per-draw weight buffer. Seeking changes only uniforms, not particle data.
use bytemuck::{Pod, Zeroable};
use glam::Vec3;
use voxlet_format::staging::{Reveal, Staging};
use voxlet_sim::SimFrameSnapshot;

#[repr(C)]
#[derive(Debug, Default, Clone, Copy, Pod, Zeroable)]
pub(crate) struct StageUniform {
    mode: [u32; 4],
    origin_trail: [f32; 4],
    direction_flow: [f32; 4],
    appearance: [f32; 4],
}

impl StageUniform {
    fn axis(&mut self, from: [f32; 3], to: [f32; 3]) -> [u32; 4] {
        let v = Vec3::from(to) - Vec3::from(from);
        self.origin_trail[..3].copy_from_slice(&from);
        self.direction_flow[..3].copy_from_slice(&(v / v.length_squared()).to_array());
        [2, 0, 0, 0]
    }
}

#[derive(Default)]
pub(crate) struct StageBuffers {
    pub prefix: Vec<f32>,
    pub pending: bool,
    tracks: Vec<StageUniform>,
}

impl StageBuffers {
    pub fn new(stage: Option<&Staging>) -> Self {
        let mut buffers = Self::default();
        let Some(stage) = stage else { return buffers };
        for track in &stage.surfaces {
            let mut u = StageUniform::default();
            u.origin_trail[3] = track.trail;
            u.direction_flow[3] = f32::from(track.keys.iter().any(|k| k.flow != 0.));
            let offset = buffers.prefix.len() as u32;
            u.mode = match &track.reveal {
                Reveal::Horizontal => [1, 0, 0, 0],
                Reveal::Axis { from, to } => u.axis(*from, *to),
                // A straight stroke has the exact same rank as its axis.
                Reveal::Path { points } if points.len() == 2 => u.axis(points[0], points[1]),
                Reveal::Radial { center, radius } => {
                    u.origin_trail[..3].copy_from_slice(center);
                    u.direction_flow[0] = 1. / radius;
                    [3, 0, 0, 0]
                }
                Reveal::Noise { seed } => [4, 0, *seed, 0],
                Reveal::Mask { size, values } => {
                    buffers
                        .prefix
                        .extend(values.iter().map(|v| f32::from(*v) / 255.));
                    [5, offset, size[0], size[1]]
                }
                Reveal::Path { points } => {
                    let mut length = 0.;
                    for (index, p) in points.iter().enumerate() {
                        if index > 0 {
                            length += Vec3::from(*p).distance(Vec3::from(points[index - 1]));
                        }
                        buffers.prefix.extend_from_slice(p);
                        buffers.prefix.push(length);
                    }
                    u.direction_flow[0] = 1. / length;
                    [6, offset, points.len() as u32, 0]
                }
            };
            buffers.tracks.push(u);
        }
        buffers.pending = !buffers.prefix.is_empty();
        buffers
    }

    pub fn uniform(&self, frame: &SimFrameSnapshot, actor: u32, binding: u32) -> StageUniform {
        let Some((index, key)) = frame
            .staging
            .as_ref()
            .and_then(|s| s.surfaces.get(&(actor, binding)))
        else {
            return StageUniform::default();
        };
        let Some(mut u) = self.tracks.get(*index).copied() else {
            return StageUniform::default();
        };
        if key.progress >= 1. && key.emission == 0. && key.glow == 0. && u.direction_flow[3] == 0. {
            return StageUniform::default();
        }
        u.appearance = [key.progress, key.emission, key.flow, key.glow];
        u
    }
}
