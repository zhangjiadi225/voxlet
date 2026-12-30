use super::{LightField, LightSample};
use bytemuck::{Pod, Zeroable};

type Vector = [f32; 4];

#[repr(C)]
#[derive(Clone, Copy, Zeroable, Pod)]
pub(super) struct Grade {
    pub adjustments: Vector,
    pub flags: [u32; 4],
    pub feather: Vector,
    pub frame_feather: Vector,
    pub crop: Vector,
}

#[repr(C)]
#[derive(Clone, Copy, Zeroable, Pod)]
struct Emitter {
    range: [u32; 4],
    seed: u32,
    gain: f32,
    padding: [u32; 2],
    controls: Vector,
    stops: [Vector; 6],
}

#[repr(C)]
#[derive(Clone, Copy, Zeroable, Pod)]
struct Flare {
    center: [f32; 2],
    rays: u32,
    extent: f32,
    color: Vector,
    glow: Vector,
    profiles: [Vector; 6],
}

/// Mirrors shaders/light/common.wgsl. The same camera, sampled controls and
/// emitter ranges drive both the generation dispatch and the final response.
#[repr(C)]
#[derive(Clone, Copy, Zeroable, Pod)]
pub(super) struct Frame {
    view: Vector,
    lens: Vector,
    timing: Vector,
    anchor_offset: u32,
    pub point_count: u32,
    diffusion_count: u32,
    flare_count: u32,
    response: f32,
    intensity: f32,
    power: f32,
    padding: f32,
    diffusion: [Vector; 6],
    sky: [Vector; 9],
    flares: [Flare; 4],
    emitters: [Emitter; 8],
}

fn rgb([r, g, b]: [f32; 3]) -> Vector {
    [r, g, b, 0.]
}

impl Frame {
    pub fn new(field: &LightField, sample: &LightSample, [w, h]: [u32; 2]) -> Self {
        let mut frame = Self {
            view: [w as f32, h as f32, sample.center[0], sample.center[1]],
            lens: [sample.radius, sample.angle, sample.tilt, sample.stretch],
            timing: [
                sample.time,
                sample.flatten,
                sample.collapse,
                field.reference_height,
            ],
            response: field.response,
            anchor_offset: 2 * field.tracks.len() as u32,
            diffusion_count: field.diffusion.len() as u32,
            flare_count: sample.flares.len() as u32,
            ..Self::zeroed()
        };
        for (dst, src) in frame.diffusion.iter_mut().zip(&field.diffusion) {
            // One offset per diffusion band per frame, reused by every pixel.
            let spread = 0.43 * src[0].exp2();
            *dst = [src[0], src[1], spread / w as f32, spread / h as f32];
        }
        if let Some(s) = &sample.atmosphere {
            frame.intensity = s.intensity;
            frame.power = s.power;
            frame.sky = [
                s.gradient[0],
                s.gradient[1],
                s.horizon,
                s.cloud,
                s.penumbra[0],
                s.penumbra[1],
                s.accents[0],
                s.accents[1],
                s.accents[2],
            ]
            .map(rgb);
        }
        for (dst, src) in frame.flares.iter_mut().zip(&sample.flares) {
            dst.center = src.center;
            dst.color = rgb(src.color);
            dst.rays = src.rays.len() as u32;
            dst.glow = *bytemuck::cast_ref(&src.glow);
            dst.profiles[..src.rays.len()].copy_from_slice(&src.rays);
            // Ignore the tails only beyond four Gaussian radii.
            let extent = src.glow[0][0].max(src.glow[1][0]) * 4.;
            dst.extent = src.rays.iter().fold(extent, |r, ray| {
                r.max(ray[1].hypot(36. * ray[2] / field.reference_height))
            });
        }
        for (dst, src) in frame.emitters.iter_mut().zip(&sample.emitters) {
            frame.point_count += src.points(field) as u32;
            dst.range = [
                frame.point_count,
                src.kind as u32,
                src.count,
                src.samples.unwrap_or(1),
            ];
            dst.seed = src.seed;
            dst.gain = src.gain;
            dst.controls = src.controls.unwrap_or_default();
            for (stop, color) in dst.stops.iter_mut().zip(&src.colors) {
                *stop = rgb(*color);
            }
        }
        frame
    }
}

pub(super) fn sources(field: &LightField) -> Vec<Vector> {
    // Even a field of purely procedural emitters needs a valid storage binding.
    let mut data = Vec::with_capacity(field.tracks.len() * 2 + field.anchors.len());
    for &[u, v, gain, a, x, y, speed] in &field.tracks {
        data.extend([[u, v, gain, a], [x, y, speed, 0.]]);
    }
    data.extend(field.anchors.iter().map(|&[x, y]| [x, y, 0., 0.]));
    if data.is_empty() {
        data.push([0.; 4]);
    }
    data
}
