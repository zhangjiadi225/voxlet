use super::{Frame, SourceMap};
use crate::playback::{pixel_frame, DecodedPixels};
use glam::{Vec2, Vec3};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use voxlet_format::CardFacing;
use voxlet_sim::observation::ActorPose;

/// The generated pixel representation uses a yaw billboard, bottom-origin
/// normalized pivot and top-origin source rows. Match card.wgsl before effects.
pub(super) struct Card {
    corner: Vec3,
    x: Vec3,
    y: Vec3,
    width: usize,
    height: usize,
}
impl Card {
    pub(super) fn point(&self, p: Vec2) -> Vec3 {
        self.corner + self.x * p.x + self.y * p.y
    }
    fn opaque(&self, px: Vec2, pixels: &DecodedPixels) -> bool {
        if px.min_element() < 0. || px.x >= self.width as f32 || px.y >= self.height as f32 {
            return false;
        }
        pixels.opaque(px.x as usize, px.y as usize)
    }
    fn depth(&self, p: Vec3, forward: Vec3, pixels: &DecodedPixels) -> Option<f32> {
        let normal = self.x.cross(self.y);
        let d = (self.corner - p).dot(normal) / forward.dot(normal);
        let local = p + forward * d - self.corner;
        let px = Vec2::new(
            local.dot(self.x) / self.x.length_squared(),
            local.dot(self.y) / self.y.length_squared(),
        );
        self.opaque(px, pixels).then_some(d)
    }
}

impl Frame<'_> {
    pub(super) fn card(&self, pose: &ActorPose) -> Result<Card, String> {
        let [draw] = self
            .observed
            .frame
            .card_instances
            .get(pose.cards.clone())
            .ok_or("invalid card range")?
        else {
            return Err("expected a single pixel actor".into());
        };
        if !matches!(draw.facing, CardFacing::CameraBillboardYaw)
            || [
                draw.wind_amplitude,
                draw.ffd_bend,
                draw.ffd_squash,
                draw.ffd_hair_wave,
                draw.ffd_blink,
            ]
            .iter()
            .any(|&c| c != 0.)
        {
            return Err("visibility needs undeformed pixel cards".into());
        }
        let card = self
            .scene
            .world()
            .cards
            .get(draw.card_index as usize)
            .ok_or("missing card")?;
        let (sin, cos) = draw.roll.sin_cos();
        let right = self.right * cos + Vec3::Z * sin;
        let up = Vec3::Z * cos - self.right * sin;
        let [w, h] = draw.size_voxels.to_array();
        let [px, py] = card.pivot_uv;
        if w <= 0. || h <= 0. || self.forward.dot(right.cross(up)).abs() < 1e-5 {
            return Err("edge-on or empty card".into());
        }
        Ok(Card {
            corner: draw.anchor_world - right * w * px + up * h * (1. - py),
            x: right * w / card.width as f32,
            y: -up * h / card.height as f32,
            width: card.width.into(),
            height: card.height.into(),
        })
    }

    pub(super) fn visibility(&self, actor: &str, part: &str) -> Result<Value, String> {
        let pose = self.observed.actor(actor)?;
        let SourceMap::Pixels { frames } = self.map(actor)? else {
            return Err("expected a pixel actor".into());
        };
        if !self.observed.frame.surfel_instances.is_empty() {
            return Err("mixed geometry needs a rendered visibility comparison".into());
        }
        let crate::playback::PixelFrame {
            index: fi,
            map,
            pixels,
        } = pixel_frame(self.scene.world(), frames, self.observed, pose)?;
        let target = self.card(pose)?;
        let region = map.parts.get(part).ok_or("missing part")?;
        let mut others = vec![];
        for other in &self.observed.actors {
            if other.actor_id == actor {
                continue;
            }
            let SourceMap::Pixels { frames } = self.map(&other.actor_id)? else {
                continue;
            };
            let pixels = pixel_frame(self.scene.world(), frames, self.observed, other)?.pixels;
            others.push((&other.actor_id, self.card(other)?, pixels));
        }
        let mut by_actor = BTreeMap::<&str, usize>::new();
        let (mut visible, mut clipped, mut ties) = (0, 0, 0);
        let mut in_frame = 0u32;
        for (col, row) in pixels.visible_cells(&region.runs) {
            in_frame += 1;
            let cell = Vec2::new(f32::from(col) + 0.5, f32::from(row) + 0.5);
            let p = target.point(cell);
            let screen = self.screen(p);
            if screen.min_element() < 0. || screen.cmpge(self.size).any() {
                clipped += 1;
                continue;
            }
            let front = others
                .iter()
                .filter_map(|(id, card, pixels)| {
                    card.depth(p, self.forward, pixels).map(|t| (id, t))
                })
                .min_by(|a, b| a.1.total_cmp(&b.1));
            match front {
                Some((id, t)) if t < -1e-4 => *by_actor.entry(id).or_default() += 1,
                Some((_, t)) if t.abs() <= 1e-4 => ties += 1,
                _ => visible += 1,
            }
        }
        Ok(
            json!({"method":"projected_source_centers","actor":actor,"part":part,"frame":fi,
            "source_contributors":region.visible,"visible_in_frame":in_frame,"visible_in_scene":visible,"within_actor":region.occluded_by,
            "blocked_by_actor":by_actor,"offscreen":clipped,"below_alpha_cutoff":region.visible.checked_sub(in_frame).ok_or("inconsistent source contributor count")?,"ambiguous_depth":ties}),
        )
    }
}
