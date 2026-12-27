//! Unlit diagnostic raster of a sampled simulation. It deliberately produces
//! no approval capture or GPU timing. Pixels are straight-alpha sRGB.
mod voxels;
use crate::playback::particle::{draw_matrices, matrix};
use glam::{Mat2, Quat, Vec2, Vec3};
use voxlet_format::{CardFacing, PixelCardAsset, VoxletLimits, VoxletWorldBundle};
use voxlet_sim::observation::ObservedFrame;

struct Canvas {
    width: u32,
    height: u32,
    target: Vec3,
    right: Vec3,
    up: Vec3,
    forward: Vec3,
    scale: Vec2,
    depth: Vec<f32>,
    rgba: Vec<u8>,
    remaining: usize,
}

impl Canvas {
    fn vector(&self, v: Vec3) -> Vec2 {
        Vec2::new(self.right.dot(v), -self.up.dot(v)) * self.scale
    }
    fn screen(&self, v: Vec3) -> Vec2 {
        Vec2::new(self.width as f32, self.height as f32) * 0.5 + self.vector(v - self.target)
    }
    fn blend(&mut self, i: usize, z: f32, color: [u8; 4]) {
        if color[3] == 0 || z > self.depth[i] + 1e-5 {
            return;
        }
        self.depth[i] = z;
        let dst = &mut self.rgba[i * 4..i * 4 + 4];
        let a = u32::from(color[3]) * 255;
        let b = u32::from(dst[3]) * (255 - u32::from(color[3]));
        for k in 0..3 {
            dst[k] =
                ((a * u32::from(color[k]) + b * u32::from(dst[k]) + (a + b) / 2) / (a + b)) as u8;
        }
        dst[3] = ((a + b + 127) / 255) as u8;
    }

    // Project a parallelogram and sample its local [-1,1] square at pixel centres.
    // A bounded work counter also covers tiny assets scaled across the whole view.
    fn plane(
        &mut self,
        center: Vec3,
        x: Vec3,
        y: Vec3,
        color: impl Fn(Vec2) -> [u8; 4],
    ) -> Result<(), String> {
        let c = self.screen(center);
        let u = self.vector(x);
        let v = self.vector(y);
        let basis = Mat2::from_cols(u, v);
        if !basis.is_finite() || !c.is_finite() || basis.determinant().abs() < 1e-8 {
            return Ok(());
        }
        let extent = u.abs() + v.abs();
        let limit = Vec2::new(self.width as f32, self.height as f32);
        let [x0, y0] = (c - extent)
            .floor()
            .clamp(Vec2::ZERO, limit)
            .as_uvec2()
            .to_array();
        let [x1, y1] = (c + extent)
            .ceil()
            .clamp(Vec2::ZERO, limit)
            .as_uvec2()
            .to_array();
        self.remaining = self
            .remaining
            .checked_sub(((x1 - x0) * (y1 - y0)) as usize)
            .ok_or("CPU preview overdraw budget exceeded, reduce size or crop the scene")?;
        let inv = basis.inverse();
        let depth = self.forward.dot(center - self.target);
        let dz = Vec2::new(self.forward.dot(x), self.forward.dot(y));
        for row in y0..y1 {
            for col in x0..x1 {
                let uv = inv * (Vec2::new(col as f32 + 0.5, row as f32 + 0.5) - c);
                if uv.abs().max_element() <= 1. {
                    self.blend(
                        (row * self.width + col) as usize,
                        depth + dz.dot(uv),
                        color(uv),
                    );
                }
            }
        }
        Ok(())
    }
    fn card(
        &mut self,
        world: &VoxletWorldBundle,
        card: &PixelCardAsset,
        index: usize,
        corner: Vec3,
        x: Vec3,
        y: Vec3,
    ) -> Result<(), String> {
        let (w, h) = (usize::from(card.width), usize::from(card.height));
        if w == 0 || h == 0 {
            return Err("empty card".into());
        }
        let bytes = if card.is_true_color() {
            card.decode_true_color_frame_rgba(index)
                .ok_or("missing color frame")?
        } else {
            card.frames
                .get(index)
                .ok_or("missing indexed frame")?
                .iter()
                .flat_map(|&id| world.palette.slot(id).albedo_rgba)
                .collect()
        };
        if bytes.len() != w * h * 4 {
            return Err("incomplete card".into());
        }
        self.plane(corner + (x + y) * 0.5, x * 0.5, y * 0.5, |p| {
            let u = (((p.x + 1.) * 0.5 * w as f32) as usize).min(w - 1);
            let v = (((p.y + 1.) * 0.5 * h as f32) as usize).min(h - 1);
            let i = 4 * (v * w + u);
            [bytes[i], bytes[i + 1], bytes[i + 2], bytes[i + 3]]
        })
    }
}

/// Flat colors, evaluated poses and orthographic depth for composition checks.
/// Particle footprints are projected discs. Lighting and translucent intersections
/// require a separate renderer capture.
pub fn raster(
    world: &VoxletWorldBundle,
    observed: &ObservedFrame,
    [width, height]: [u32; 2],
) -> Result<Vec<u8>, String> {
    if width.min(height) == 0 || width.max(height) > 4096 {
        return Err("CPU preview dimensions must be 1..4096".into());
    }
    let limits = VoxletLimits::default();
    let frame = &observed.frame;
    let (target, right, up, forward, hw, hh) =
        frame.camera.ortho_basis(width as f32 / height as f32);
    let n = (width * height) as usize;
    let mut out = Canvas {
        width,
        height,
        target,
        right,
        up,
        forward,
        scale: Vec2::new(width as f32 / hw, height as f32 / hh) * 0.5,
        depth: vec![f32::INFINITY; n],
        rgba: vec![0; n * 4],
        remaining: limits.max_uncompressed_bytes,
    };
    out.voxels(world, frame)?;
    let mut points = limits.max_surfel_points_per_frame;
    for draw in &frame.surfel_instances {
        let asset = world
            .surfels
            .get(draw.surfel_index as usize)
            .ok_or("missing particle asset")?;
        points = points
            .checked_sub(asset.point_count())
            .ok_or("CPU preview exceeds full particle budget")?;
        let mats = draw_matrices(observed, draw, asset)?;
        let start = draw.morph_weight_offset as usize;
        let weights = frame
            .surfel_morph_weights
            .get(start..start + draw.morph_weight_count as usize)
            .ok_or("invalid morph range")?;
        for (i, &packed) in asset.points.iter().enumerate() {
            let transform = matrix(asset, i, &mats)?;
            let sample = asset.unpack_point(packed);
            let (pos, normal, radius) = if weights.is_empty() {
                (sample.pos, sample.normal, sample.radius)
            } else {
                asset
                    .eval_local_morphed(i, weights)
                    .ok_or("missing surface sample")?
            };
            let normal = Vec3::from(normal);
            let axis = normal.any_orthonormal_vector();
            let x = transform.transform_vector3(axis * radius);
            let y = transform.transform_vector3(normal.cross(axis) * radius);
            let [r, g, b] = draw.material_override.map_or(sample.rgb, |m| m.rgb);
            out.plane(transform.transform_point3(pos.into()), x, y, |uv| {
                if uv.length_squared() <= 1. {
                    [r, g, b, 255]
                } else {
                    [0; 4]
                }
            })?;
        }
    }
    for d in &frame.card_instances {
        let card = world
            .cards
            .get(d.card_index as usize)
            .ok_or("missing pixel card")?;
        let (rx, rz) = if matches!(d.facing, CardFacing::CameraBillboardYaw) {
            let (s, c) = d.roll.sin_cos();
            (right * c + Vec3::Z * s, Vec3::Z * c - right * s)
        } else {
            let q = Quat::from_euler(glam::EulerRot::ZYX, d.yaw, d.pitch, d.roll);
            (q * Vec3::X, q * Vec3::Z)
        };
        let x = rx * d.size_voxels.x;
        let y = -rz * d.size_voxels.y;
        let corner = d.anchor_world - x * card.pivot_uv[0] - y * (1. - card.pivot_uv[1]);
        out.card(world, card, d.frame_index as usize, corner, x, y)?;
    }
    for d in &frame.layer_instances {
        let card = world
            .cards
            .get(d.card_index)
            .ok_or("missing layer drawing")?;
        let t = d.tile_to_world;
        out.card(
            world,
            card,
            usize::from(d.frame),
            t.transform_point3(Vec3::ZERO),
            t.transform_vector3(Vec3::X * f32::from(card.width)),
            t.transform_vector3(Vec3::Y * f32::from(card.height)),
        )?;
    }
    Ok(out.rgba)
}
