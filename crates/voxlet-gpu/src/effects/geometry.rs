//! Expand tracks into the same packed instance format as the low-level view layer.
//! Screen effects use virtual pixels. Ground ellipses keep their world coordinates
//! until the vertex stage. Both test against the scene's linear depth.
use super::STRIDE;
use crate::types::CameraUniformGpu;
use glam::{Mat4, Vec2, Vec3, Vec4};
use std::{collections::VecDeque, f32::consts::TAU};

#[derive(Clone, Copy)]
pub(super) struct Paint {
    rgba: [f32; 4],
    depth: Option<f32>,
}

impl Paint {
    pub(super) fn new(color: u32, alpha: f32, depth: Option<f32>) -> Self {
        let channel = |shift: u32| ((color >> shift) & 255) as f32 / 255.0;
        Self {
            rgba: [channel(16), channel(8), channel(0), alpha],
            depth,
        }
    }

    fn fade(mut self, opacity: f32) -> Self {
        self.rgba[3] *= opacity;
        self
    }
}

pub(super) struct Canvas<'a> {
    projection: Mat4,
    origin: Vec3,
    forward: Vec3,
    depth_span: f32,
    ground_z: f32,
    size: Vec2,
    quads: &'a mut Vec<[f32; STRIDE]>,
}

impl<'a> Canvas<'a> {
    pub(super) fn new(camera: &CameraUniformGpu, quads: &'a mut Vec<[f32; STRIDE]>) -> Self {
        Self {
            projection: Mat4::from_cols_array_2d(&camera.view_proj),
            origin: Vec3::from_slice(&camera.cam_origin),
            forward: Vec3::from_slice(&camera.cam_forward),
            depth_span: camera.cam_origin[3],
            ground_z: camera.effect_params[2],
            size: Vec2::from_slice(&camera.viewport_time),
            quads,
        }
    }

    // XY are screen pixels, Z is the linear scene depth. Keep clip W for
    // perspective-correct interpolation along beams and trail segments.
    pub(super) fn project(&self, p: Vec3, depth: Option<f32>) -> Option<Vec4> {
        let clip = self.projection * p.extend(1.0);
        if !clip.is_finite() || clip.w <= 0.0 || clip.z < 0.0 || clip.z > clip.w {
            return None;
        }
        // Let hardware clip partially visible ribbons, even when both ends are outside.
        let ndc = clip.truncate() / clip.w;
        let xy = (ndc.truncate() * Vec2::new(0.5, -0.5) + Vec2::splat(0.5)) * self.size;
        // Match compute_ortho_depth in common.wgsl. Under parallax the clip-space
        // z/w is nonlinear, while cards, bricks and particles still write linear depth.
        let scene_depth = depth.unwrap_or_else(|| {
            ((p - self.origin).dot(self.forward) / self.depth_span).clamp(0.0001, 0.9999)
        });
        xy.is_finite()
            .then(|| xy.extend(scene_depth).extend(clip.w))
    }

    fn push(&mut self, record: [f32; STRIDE]) {
        if record[11] > 0.0 && record[7] < 1.0 && record.iter().all(|v| v.is_finite()) {
            self.quads.push(record);
        }
    }

    fn circle(&mut self, at: Vec3, radius: f32, inner: f32, falloff: f32, paint: Paint) {
        let center = at.truncate() / self.size;
        let scale = Vec2::splat(radius) / self.size;
        let [r, g, b, a] = paint.rgba;
        self.push([
            center.x, center.y, scale.x, 0.0, 0.0, scale.y, at.z, inner, r, g, b, a, 0.0, falloff,
            0.0, TAU,
        ]);
    }

    fn segment(&mut self, from: Vec4, to: Vec4, width: f32, falloff: f32, paint: Paint) {
        // Inverse-W weights can be scaled by one common factor, so the
        // far endpoint can use 1 and the near endpoint only needs one float.
        let weight = to.w / from.w;
        let (from, to) = (from.truncate(), to.truncate());
        let center = (from + to) * 0.5;
        let delta = (to - from) * 0.5;
        let Some(axis) = delta.truncate().try_normalize() else {
            return;
        };
        let cross = axis.perp() * (width * 0.5) / self.size;
        let xy = center.truncate() / self.size;
        let extent = delta.truncate() / self.size;
        let [r, g, b, a] = paint.rgba;
        self.push([
            xy.x, xy.y, extent.x, extent.y, cross.x, cross.y, center.z, 0.0, r, g, b, a, 2.0,
            falloff, delta.z, weight,
        ]);
    }

    pub(super) fn shadow(
        &mut self,
        at: Vec3,
        [width, length, height]: [f32; 3],
        light: Vec3,
        ground_z: Option<f32>,
        falloff: f32,
        paint: Paint,
    ) {
        // Model the caster by a vertical segment. Its projected midpoint
        // shifts the footprint and its projected length stretches the major axis.
        let plane = ground_z.unwrap_or(self.ground_z);
        let slope = light.truncate() / -light.z;
        let along = slope.try_normalize().unwrap_or(Vec2::X);
        let center = at.truncate() + slope * ((at.z - plane).max(0.0) + height * 0.5);
        let axis = along * ((length + height * slope.length()) * 0.5);
        let cross = along.perp() * (width * 0.5);
        let [r, g, b, a] = paint.rgba;
        self.push([
            center.x,
            center.y,
            axis.x,
            axis.y,
            cross.x,
            cross.y,
            plane,
            0.0,
            r,
            g,
            b,
            a,
            3.0,
            falloff,
            paint.depth.unwrap_or(-1.0),
            TAU,
        ]);
    }

    pub(super) fn glow(&mut self, at: Vec3, radius: f32, paint: Paint) {
        self.circle(at, radius, 0.0, 2.0, paint);
    }

    pub(super) fn beam(&mut self, at: Vec4, to: Vec4, width: f32, glow: f32, paint: Paint) {
        if glow > 0.0 {
            self.segment(at, to, width + 2.0 * glow, 1.8, paint.fade(0.7));
        }
        self.segment(at, to, width, 0.0, paint);
    }

    pub(super) fn shockwave(&mut self, at: Vec3, radius: f32, width: f32, t: f32, paint: Paint) {
        let outer = width.min(radius) + (radius - width).max(0.0) * t * (2.0 - t);
        let inner = (1.0 - width / outer).max(0.0);
        self.circle(at, outer, inner, 0.0, paint.fade(1.0 - t));
    }

    pub(super) fn burst(
        &mut self,
        at: Vec3,
        count: u32,
        (radius, width): (f32, f32),
        seed: u32,
        t: f32,
        paint: Paint,
    ) {
        // Each streak has a fixed angular sector and travel scale. No frame RNG.
        let mut state = seed;
        let mut unit = || {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (state >> 8) as f32 / 16_777_216.0
        };
        let head = 1.0 - (1.0 - t).powi(3);
        for i in 0..count {
            let angle = TAU * (i as f32 + unit()) / count as f32;
            let ray = Vec2::from_angle(angle).extend(0.0);
            let distance = radius * (0.55 + 0.45 * unit());
            let start = at + ray * (distance * head * 0.85);
            let end = at + ray * (distance * head + width * (1.0 - t));
            self.segment(
                start.extend(1.),
                end.extend(1.),
                width * (1.0 - t * 0.7),
                0.0,
                paint.fade(1.0 - t),
            );
        }
    }
}

#[derive(Clone, Default)]
pub(super) struct Trail(VecDeque<(u64, Vec3)>);

impl Trail {
    pub(super) fn clear(&mut self) {
        self.0.clear();
    }

    pub(super) fn record(&mut self, time: u64, world: Vec3, history: u32, threshold: Option<f32>) {
        if self.0.back().is_some_and(|(t, _)| *t == time) {
            self.0.pop_back();
        }
        if self
            .0
            .back()
            .is_some_and(|(t, p)| *t > time || threshold.is_some_and(|max| p.distance(world) > max))
        {
            self.clear();
        }
        let earliest = time.saturating_sub(u64::from(history));
        while self.0.front().is_some_and(|(t, _)| *t < earliest) {
            self.0.pop_front();
        }
        self.0.push_back((time, world));
    }

    pub(super) fn draw(&self, canvas: &mut Canvas<'_>, history: u32, width: f32, paint: Paint) {
        let Some(&(time, _)) = self.0.back() else {
            return;
        };
        let mut previous = None;
        for &(t, world) in &self.0 {
            let current = canvas.project(world, paint.depth);
            if let (Some(start), Some(end)) = (previous, current) {
                let life = 1.0 - (time - t) as f32 / history as f32;
                canvas.segment(start, end, width * life, 0.4, paint.fade(life));
            }
            previous = current;
        }
    }
}
