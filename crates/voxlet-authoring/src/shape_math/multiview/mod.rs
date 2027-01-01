//! Recover material points and horizontal visual hulls from *fit observations only*.
//! No project, images, validation labels or camera fitting are needed by this module.
mod fit;
mod hull;
mod points;

use crate::calibration::{AnchorRole, CalibrationRole, FrozenCamera};
use glam::{DVec2, DVec3};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub use fit::Conditioning;
pub use hull::{Ellipse, EllipseMode, Patch, Row, RowCoverage, Section, SectionEstimate};
pub use points::{PointEstimate, Residual, ViewPose};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub views: Vec<View>,
    #[serde(default)]
    pub sections: Vec<Section>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct View {
    pub id: String,
    pub role: CalibrationRole,
    pub camera: FrozenCamera,
    #[serde(default)]
    pub landmarks: Vec<Landmark>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Landmark {
    pub id: String,
    pub role: AnchorRole,
    /// Registered canvas pixel coordinates. A missing value is explicitly unobserved.
    pub px: Option<[f64; 2]>,
    #[serde(default = "one")]
    pub sigma_px: f64,
}

fn one() -> f64 {
    1.
}

#[derive(Debug, Serialize)]
pub struct Output {
    pub landmarks: BTreeMap<String, PointEstimate>,
    pub sections: Vec<SectionEstimate>,
}

pub(super) struct Projection {
    right: DVec3,
    down: DVec3,
    origin: DVec2,
    scale: f64,
    size: DVec2,
    yaw: f64,
    /// Pitch after choosing the representative yaw in [0, 180).
    axis_pitch: f64,
}

impl Projection {
    pub(super) fn new(c: &FrozenCamera) -> Result<Self, String> {
        let [width, height] = c.size;
        if c.parallax != 0.
            || !(-90.0..=90.0).contains(&c.pitch_deg)
            || !c.yaw_deg.is_finite()
            || c.target.iter().any(|x| !x.is_finite())
            || !c.ortho_height.is_finite()
            || c.ortho_height < 16.
            || width == 0
            || height == 0
            || width as f64 / (height as f64) < 0.1
        {
            return Err(
                "expected frozen orthographic framing (height >= 16, aspect >= 0.1, no parallax)"
                    .into(),
            );
        }
        // Share the simulation's z-up axes. The rendered image snaps the target
        // in camera space, whereas CPU anchor measurements use the raw target.
        let camera = voxlet_sim::CameraState {
            target: c.target.into(),
            yaw_rad: c.yaw_deg.to_radians(),
            pitch_rad: c.pitch_deg.to_radians(),
            ortho_height_voxels: c.ortho_height,
        };
        let (target, right, up, ..) = camera.ortho_basis(width as f32 / height as f32);
        let unit = c.ortho_height / height as f32;
        let center = |dir: glam::Vec3| {
            let p = target.dot(dir);
            if c.pixel_snap {
                (p / unit).round() * unit
            } else {
                p
            }
        };
        let size = DVec2::new(width as f64, height as f64);
        let origin =
            DVec2::new(center(right) as f64, center(-up) as f64) - size * 0.5 * unit as f64;
        if !origin.is_finite() {
            return Err("camera origin overflows the frozen coordinate system".into());
        }
        let yaw = f64::from(c.yaw_deg).rem_euclid(360.);
        Ok(Self {
            right: right.as_dvec3(),
            down: (-up).as_dvec3(),
            origin,
            scale: (unit as f64).recip(),
            size,
            yaw: yaw.rem_euclid(180.),
            axis_pitch: if yaw >= 180. {
                -f64::from(c.pitch_deg)
            } else {
                f64::from(c.pitch_deg)
            },
        })
    }

    /// Use the registered angles here. The f32 renderer's sin(π) need not
    /// be exactly zero, while distinct near-parallel rays can still encode depth.
    fn same_view_axis(&self, other: &Self) -> bool {
        (self.yaw == other.yaw && self.axis_pitch == other.axis_pitch)
            || (self.axis_pitch.abs() == 90. && other.axis_pitch.abs() == 90.)
    }

    pub(super) fn project(&self, point: DVec3) -> DVec2 {
        (DVec2::new(point.dot(self.right), point.dot(self.down)) - self.origin) * self.scale
    }

    /// The linear part of the same camera, independent of target and pixel snapping.
    pub(super) fn project_vector(&self, vector: DVec3) -> DVec2 {
        DVec2::new(vector.dot(self.right), vector.dot(self.down)) * self.scale
    }
}

fn valid_id(id: &str) -> bool {
    !id.trim().is_empty() && id.len() <= 128 && !id.chars().any(char::is_control)
}

/// An additional horizontal direction midway through the largest unsampled
/// interval. Opposing views give the same axis, so the search is modulo 180°.
fn next_yaw(views: impl Iterator<Item = f64>) -> Option<f64> {
    let mut angles = views.collect::<Vec<_>>();
    angles.sort_by(f64::total_cmp);
    let wrap = *angles.first()? + 180.;
    angles.push(wrap);
    let mut gap = 0.;
    let mut mid = 0.;
    for pair in angles.windows(2) {
        if pair[1] - pair[0] > gap {
            gap = pair[1] - pair[0];
            mid = pair[0] + gap / 2.;
        }
    }
    Some(mid.rem_euclid(180.))
}

pub fn solve(input: &Request) -> Result<Output, String> {
    if input.views.is_empty() || input.views.len() > 64 || input.sections.len() > 1024 {
        return Err("multiview requires 1..=64 fit views and at most 1024 sections".into());
    }
    let mut cameras = BTreeMap::new();
    let mut observations: BTreeMap<&str, Vec<points::Sample<'_>>> = BTreeMap::new();
    let mut count = 0usize;
    for view in &input.views {
        if view.role != CalibrationRole::Fit
            || !valid_id(&view.id)
            || cameras.contains_key(&view.id)
        {
            return Err("views require distinct fit IDs".into());
        }
        let projection = Projection::new(&view.camera).map_err(|e| format!("{}: {e}", view.id))?;
        // Accumulating many turns in f32 before converting to radians can make
        // two registrations of the same view look independent. Retain the real
        // playback basis, but keep its drift well below the 1e-5 hull cutoff.
        let yaw = f64::from(view.camera.yaw_deg).rem_euclid(360.);
        let (s, c) = yaw.to_radians().sin_cos();
        if projection.right.truncate().distance(DVec2::new(c, s)) > 2.5e-6 {
            return Err(format!(
                "{}: accumulated yaw_deg loses camera precision; re-register the view with an equivalent angle in [0, 360)",
                view.id
            ));
        }
        cameras.insert(view.id.clone(), projection);
        count = count.saturating_add(view.landmarks.len());
        if count > 32768 {
            return Err("multiview exceeds 32768 landmark observations".into());
        }
    }
    for view in &input.views {
        let projection = &cameras[&view.id];
        let mut seen = BTreeSet::new();
        for mark in &view.landmarks {
            if mark.role != AnchorRole::Fit
                || !valid_id(&mark.id)
                || !seen.insert(&mark.id)
                || !(1e-4..=1e6).contains(&mark.sigma_px)
                || mark.px.is_some_and(|[u, v]| {
                    !(0.0..=projection.size.x).contains(&u)
                        || !(0.0..=projection.size.y).contains(&v)
                })
            {
                return Err(format!(
                    "{}: expected unique fit landmarks, in-canvas pixels and valid sigma_px",
                    view.id
                ));
            }
            observations
                .entry(&mark.id)
                .or_default()
                .push(points::Sample {
                    view: &view.id,
                    projection,
                    mark,
                });
        }
    }
    if observations.is_empty() && input.sections.is_empty() {
        return Err("provide material landmarks or horizontal silhouette sections".into());
    }
    let landmarks = observations
        .into_iter()
        .map(|(id, samples)| points::estimate(&samples).map(|p| (id.to_owned(), p)))
        .collect::<Result<_, _>>()?;
    Ok(Output {
        landmarks,
        sections: hull::estimate(&input.sections, &cameras)?,
    })
}

pub fn example() -> Request {
    let view = |id: &str, yaw_deg, u| View {
        id: id.into(),
        role: CalibrationRole::Fit,
        camera: FrozenCamera {
            target: [0.; 3],
            yaw_deg,
            pitch_deg: 0.,
            ortho_height: 64.,
            size: [256, 256],
            parallax: 0.,
            pixel_snap: false,
        },
        landmarks: vec![Landmark {
            id: "pin".into(),
            role: AnchorRole::Fit,
            px: Some([u, 120.]),
            sigma_px: 1.,
        }],
    };
    let row = |id: &str, span| Row {
        view: id.into(),
        v_px: 128.,
        coverage: RowCoverage::Full,
        foreground_px: vec![span],
        unknown_px: vec![],
    };
    Request {
        views: vec![view("a", 0., 140.), view("b", 90., 112.)],
        sections: vec![Section {
            id: "slice0".into(),
            z: 0.,
            ellipse: Some(EllipseMode::AxisAligned),
            rows: vec![row("a", [84., 172.]), row("b", [96., 160.])],
        }],
    }
}
