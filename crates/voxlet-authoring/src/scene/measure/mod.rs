//! Scene probes use a single observed pose. Quantized disc and source-pixel
//! samples answer different questions from GPU coverage and continuous collision.
pub mod calibration;
pub use calibration::{
    AnchorError, DeviationReport, DeviationViewReport, ObservedViewMeasurement, OcclusionCheck,
};
mod particles;
pub use particles::Region;
mod pixels;
use super::Scene;
use crate::playback::{locate, Location, Marker};
use glam::{Vec2, Vec3};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{cell::Cell, collections::BTreeMap};
use voxlet_compiler::{entity::SourceMap, pipelines::surface::probes::Detail};
use voxlet_sim::observation::ObservedFrame;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Subject {
    pub actor: String,
    #[serde(default)]
    pub part: Option<String>,
    #[serde(default)]
    pub patch: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SceneMarker {
    pub actor: String,
    pub marker: Marker,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Probe {
    #[serde(rename = "probe_region")]
    Region {
        region: Region,
        #[serde(default)]
        subject: Option<Subject>,
        #[serde(default)]
        details: bool,
    },
    Visibility {
        actor: String,
        part: String,
    },
    Ray {
        origin: [f32; 3],
        direction: [f32; 3],
        #[serde(default)]
        subject: Option<Subject>,
    },
    Span {
        subject: Subject,
        axis: [f32; 3],
    },
    Distance {
        first: SceneMarker,
        second: SceneMarker,
    },
    Separation {
        first: Subject,
        second: Subject,
        margin: f32,
    },
    Passage {
        body: Subject,
        first: Subject,
        second: Subject,
        axis: [f32; 3],
        margin: f32,
    },
    Support {
        actor: String,
        feet: Vec<Marker>,
        #[serde(default)]
        platform: Option<Subject>,
        #[serde(default)]
        floor_z: Option<f32>,
        tolerance: f32,
    },
}

use voxlet_compiler::entity::Product;
use voxlet_format::VoxletWorldBundle;

/// Entity probes and scene probes evaluate the same decoded oriented discs.
pub(crate) trait MeasureSource {
    fn world(&self) -> &VoxletWorldBundle;
    fn check_attachment(&self, _actor: &str, _part: &str) -> Result<(), String> {
        Ok(())
    }
    fn map(&self, actor: &str) -> Result<&SourceMap, String>;
}

impl MeasureSource for Scene {
    fn world(&self) -> &VoxletWorldBundle {
        &self.world
    }
    fn map(&self, actor: &str) -> Result<&SourceMap, String> {
        self.source_map(actor)
    }
    fn check_attachment(&self, actor: &str, part: &str) -> Result<(), String> {
        self.stage.check_attachment(actor, part)
    }
}

impl super::Stage {
    pub(crate) fn check_attachment(&self, actor: &str, part: &str) -> Result<(), String> {
        let Some(fit) = self.fittings.get(actor) else {
            return Ok(());
        };
        let source = &self.sources[&self.cast.actors[actor].asset];
        let mut id = part;
        // Pivots still exist on the shared skeleton after removing a subtree.
        for _ in 0..source.parts.len() {
            for (name, slot) in &source.sockets {
                if slot.options.iter().any(|(choice, root)| {
                    root == id && fit.selected.get(name).and_then(Option::as_ref) != Some(choice)
                }) {
                    return Err(format!("{actor}/{part}: detached equipment"));
                }
            }
            let Some(parent) = source.parts.get(id).and_then(|p| p.parent.as_deref()) else {
                return Ok(());
            };
            id = parent;
        }
        Err("cyclic part ancestry".into())
    }
}

impl MeasureSource for Product {
    fn world(&self) -> &VoxletWorldBundle {
        &self.bundle
    }
    fn map(&self, _: &str) -> Result<&SourceMap, String> {
        Ok(&self.locations)
    }
}

pub(crate) fn posed_hit(
    product: &Product,
    observed: &ObservedFrame,
    detail: Detail,
    origin: [f32; 3],
    direction: [f32; 3],
) -> Result<Option<particles::Hit>, String> {
    let origin = Vec3::from(origin);
    if !origin.is_finite() {
        return Err("nonfinite ray origin".into());
    }
    Frame::new(product, observed, [1, 1], detail)?.ray(None, origin, unit(direction)?, false)
}

/// Work counters describe this view and time only. They never enter a verdict.
#[derive(Default, Serialize)]
pub(super) struct Work {
    draws_posed: Cell<u64>,
    particles_posed: Cell<u64>,
    bounds_rejections: Cell<u64>,
    ray_disc_tests: Cell<u64>,
    drawings_decoded: Cell<u64>,
}

pub(crate) struct Frame<'a> {
    pub(super) work: Work,
    geometry: particles::Cache,
    drawings: pixels::Cache<'a>,
    scene: &'a dyn MeasureSource,
    observed: &'a ObservedFrame,
    right: Vec3,
    up: Vec3,
    forward: Vec3,
    size: Vec2,
    scale: Vec2,
    detail: Detail,
}

impl<'a> Frame<'a> {
    pub(crate) fn new(
        scene: &'a dyn MeasureSource,
        observed: &'a ObservedFrame,
        size: [u32; 2],
        detail: Detail,
    ) -> Result<Self, String> {
        let size = Vec2::new(size[0] as f32, size[1] as f32);
        if size.min_element() <= 0. {
            return Err("expected nonzero viewport".into());
        }
        let (_, right, up, forward, half_w, half_h) =
            observed.frame.camera.ortho_basis(size.x / size.y);
        Ok(Self {
            work: Default::default(),
            geometry: Default::default(),
            drawings: Default::default(),
            scene,
            observed,
            right,
            up,
            forward,
            size,
            scale: size * 0.5 / Vec2::new(half_w, half_h),
            detail,
        })
    }
    fn map(&self, actor: &str) -> Result<&'a SourceMap, String> {
        self.scene.map(actor)
    }
    fn screen_vector(&self, offset: Vec3) -> Vec2 {
        Vec2::new(offset.dot(self.right), -offset.dot(self.up)) * self.scale
    }
    fn screen(&self, p: Vec3) -> Vec2 {
        self.size * 0.5 + self.screen_vector(p - self.observed.frame.camera.target)
    }
    fn anchor(&self, actor: &str, marker: &Marker) -> Result<(Location, Vec3), String> {
        self.scene.check_attachment(actor, &marker.part)?;
        let pose = self.observed.actor(actor)?;
        let location = match self.map(actor)? {
            SourceMap::Pixels { .. } => self.drawing(pose)?.locate(marker)?,
            map => locate(self.scene.world(), map, self.observed, pose, marker)?,
        };
        let p = Vec3::from(location.position);
        let world = if location.frame.is_some() {
            self.card(pose)?.point(p.truncate())
        } else {
            p
        };
        Ok((location, world))
    }
    pub(super) fn world_point(&self, actor: &str, marker: Option<&Marker>) -> Result<Vec3, String> {
        let point = match marker {
            Some(marker) => self.anchor(actor, marker)?.1,
            None => self
                .observed
                .actor(actor)?
                .root
                .transform_point3(Vec3::ZERO),
        };
        point
            .is_finite()
            .then_some(point)
            .ok_or("non-finite site position".into())
    }
    pub(crate) fn observe(&self, actor: &str, marker: &Marker) -> Result<Value, String> {
        let (location, world) = self.anchor(actor, marker)?;
        Ok(
            json!({"marker":marker,"location":location,"world":world.to_array(),"screen_px":self.screen(world).to_array()}),
        )
    }
    pub(super) fn measure(
        &self,
        stage: &super::Stage,
        requests: &BTreeMap<String, Probe>,
        screen: Option<&Frame<'_>>,
    ) -> BTreeMap<String, Value> {
        let results = requests
            .iter()
            .map(|(name, probe)| {
                let result = match (probe, screen) {
                    (Probe::Region { .. }, Some(view)) => view.evaluate(stage, probe),
                    _ => self.evaluate(stage, probe),
                }
                .unwrap_or_else(|e| json!({"status":"unknown","reason":e}));
                (name.clone(), result)
            })
            .collect();
        if let Some(view) = screen {
            self.work
                .draws_posed
                .set(self.work.draws_posed.get() + view.work.draws_posed.get());
            self.work
                .particles_posed
                .set(self.work.particles_posed.get() + view.work.particles_posed.get());
        }
        results
    }
    fn evaluate(&self, stage: &super::Stage, probe: &Probe) -> Result<Value, String> {
        match probe {
            Probe::Region {
                region,
                subject,
                details,
            } => self.probe_region(region, subject.as_ref(), *details, |actor| {
                let asset = &stage
                    .cast
                    .actors
                    .get(actor)
                    .ok_or("missing region actor")?
                    .asset;
                let revision = &stage
                    .sources
                    .get(asset)
                    .ok_or("missing region source")?
                    .revision;
                let rep = &stage
                    .cast
                    .assets
                    .get(asset)
                    .ok_or("missing region asset")?
                    .rep;
                Ok((revision.as_str(), rep.as_str()))
            }),
            Probe::Visibility { actor, part } => self.visibility(actor, part),
            Probe::Ray {
                origin,
                direction,
                subject,
            } => {
                let origin = Vec3::from(*origin);
                if !origin.is_finite() {
                    return Err("nonfinite ray origin".into());
                }
                let hit = self.ray(subject.as_ref(), origin, unit(*direction)?, false)?;
                Ok(
                    json!({"hit":hit,"marker":hit.as_ref().map(particles::Hit::marker),"space":"world","method":"posed_particle_discs","detail":self.detail}),
                )
            }
            Probe::Span { subject, axis } => Ok(
                json!({"span":self.span(subject,unit(*axis)?)?,"units":"world","detail":self.detail}),
            ),
            Probe::Separation {
                first,
                second,
                margin,
            } => {
                let margin = nonnegative(*margin)?;
                let axes = self.separation(first, second)?;
                let lower = axes.length();
                let proved = lower > 0. && lower >= margin;
                Ok(
                    json!({"method":"posed_disc_bounds","units":"world","detail":self.detail,
                    "status":if proved {"pass"} else {"unknown"},
                    "axis_gaps":axes.to_array(),"lower_bound":lower,"required_margin":margin,
                    "reason":(!proved).then_some("bounding boxes cannot establish this separation")}),
                )
            }
            Probe::Passage {
                body,
                first,
                second,
                axis,
                margin,
            } => {
                let axis = unit(*axis)?;
                let margin = nonnegative(*margin)?;
                let [lo, hi] = self.span(body, axis)?;
                let a = self.span(first, axis)?;
                let b = self.span(second, axis)?;
                let (left, right) = if a[0] + a[1] <= b[0] + b[1] {
                    (a[1], b[0])
                } else {
                    (b[1], a[0])
                };
                let free = right - left;
                let need = hi - lo + 2. * margin;
                let gap = [lo - left, right - hi];
                let shifts = [margin - gap[0], gap[1] - margin];
                let feasible = shifts[0] <= shifts[1];
                let delta = feasible.then(|| (axis * 0f32.clamp(shifts[0], shifts[1])).to_array());
                Ok(
                    json!({"method":"projected_disc_span","units":"world","axis":axis.to_array(),"detail":self.detail,
                    "opening":free,"width":hi-lo,"gaps":gap,"required_margin":margin,"shortfall":(need-free).max(0.),
                    "fits_here":gap[0]>=margin&&gap[1]>=margin,"feasible":feasible,"translation_range":feasible.then_some(shifts),"suggested_shift":delta}),
                )
            }
            Probe::Distance { first, second } => {
                if first == second {
                    return Err("distance requires two distinct scene markers".into());
                }
                let a = self.world_point(&first.actor, Some(&first.marker))?;
                let b = self.world_point(&second.actor, Some(&second.marker))?;
                let delta = b - a;
                let distance = delta.length();
                if !distance.is_finite() {
                    return Err("non-finite marker distance".into());
                }
                Ok(
                    json!({"units":"world","distance":distance,"delta":delta.to_array(),
                    "first":a.to_array(),"second":b.to_array()}),
                )
            }
            Probe::Support {
                actor,
                feet,
                platform,
                floor_z,
                tolerance,
            } => {
                let tolerance = nonnegative(*tolerance)?;
                if feet.is_empty()
                    || platform.is_some() == floor_z.is_some()
                    || floor_z.is_some_and(|z| !z.is_finite())
                {
                    return Err(
                        "supply foot markers and either a floor height or a particle platform"
                            .into(),
                    );
                }
                let pixels = matches!(self.map(actor)?, SourceMap::Pixels { .. });
                if pixels && platform.is_some() {
                    return Err("a 2D foot can only check a baseline".into());
                }
                let mut evidence = vec![];
                let mut supported = true;
                for marker in feet {
                    let (_, foot) = self.anchor(actor, marker)?;
                    let height = match platform {
                        Some(p) => self
                            .ray(Some(p), foot, -Vec3::Z, true)?
                            .map(|hit| hit.position[2]),
                        None => *floor_z,
                    };
                    let gap = height.map(|h| foot.z - h);
                    supported &= gap.is_some_and(|z| z.abs() <= tolerance);
                    evidence.push(
                        json!({"marker":marker,"world":foot.to_array(),"height":height,"gap":gap}),
                    );
                }
                Ok(
                    json!({"method":if pixels{"pixel_baseline"}else{"foot_samples"},"units":"world","supported":supported,"feet":evidence}),
                )
            }
        }
    }
}
fn nonnegative(x: f32) -> Result<f32, String> {
    if x.is_finite() && x >= 0. {
        Ok(x)
    } else {
        Err("expected a nonnegative tolerance".into())
    }
}
fn unit(axis: [f32; 3]) -> Result<Vec3, String> {
    Vec3::from(axis)
        .try_normalize()
        .ok_or("expected a nonzero direction".into())
}
