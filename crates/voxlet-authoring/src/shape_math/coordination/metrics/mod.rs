//! Measurements are evaluated together in their native units. Only errors
//! scaled by a declared tolerance and weight take part in the common fit.
#[cfg(test)]
mod baseline;
mod geometry;

use super::{
    name, one,
    scene::{Frame, Layout},
    Request,
};
use geometry::Sample;
use glam::DVec3;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Constraint {
    pub id: String,
    pub measure: Measure,
    /// Accepted closed interval. Equal values request an exact target.
    pub range: [f64; 2],
    pub scale: f64,
    #[serde(default = "one")]
    pub weight: f64,
    /// By default apply to all requested times.
    #[serde(default)]
    pub times_ms: Vec<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relative: Option<Relative>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Relative {
    Change {
        from_ms: u32,
    },
    Ratio {
        from_ms: u32,
    },
    /// Compare to the same time in the original, unforced action.
    ClipChange {},
    ClipRatio {},
    /// Compare to a separately supplied complete master vector. The reference
    /// follows the requested time unless the author picks one particular pose.
    BaselineChange {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from_ms: Option<u32>,
    },
    BaselineRatio {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from_ms: Option<u32>,
    },
}

impl Relative {
    fn original(self) -> bool {
        matches!(self, Self::ClipChange {} | Self::ClipRatio {})
    }

    fn baseline(self) -> bool {
        matches!(
            self,
            Self::BaselineChange { .. } | Self::BaselineRatio { .. }
        )
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Measure {
    Distance {
        points: [String; 2],
    },
    /// Distance to a fixed target in the current coordinate system.
    Target {
        point: String,
        target: Vec<f64>,
    },
    /// Project a signed displacement onto an axis, independent of its length.
    Offset {
        points: [String; 2],
        axis: Vec<f64>,
    },
    /// Length of a connected open polyline.
    Path {
        points: Vec<String>,
    },
    /// Unsigned interior angle at the middle point, in degrees.
    Angle {
        points: [String; 3],
    },
    /// Closest distance between two segments, including their endpoints.
    Clearance {
        points: [String; 4],
    },
    /// Length ratio of two spans at the same time.
    Proportion {
        points: [String; 4],
    },
    Area {
        points: [String; 3],
    },
    SignedArea {
        points: [String; 3],
        #[serde(default, skip_serializing_if = "Option::is_none")]
        normal: Option<[f64; 3]>,
    },
    SignedVolume {
        points: [String; 4],
    },
    ClipDrift {
        point: String,
    },
    /// Distance to this marker in the explicit baseline at the same time.
    BaselineDrift {
        point: String,
    },
    Travel {
        point: String,
        from_ms: u32,
    },
    Seam {
        canvas: String,
        seam: String,
        field: SeamField,
    },
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SeamField {
    PreJoinGap,
    MaxAdjustment,
    MaxGap,
}

fn vector(v: &[f64], dim: usize) -> Result<DVec3, String> {
    if v.len() != dim || !v.iter().all(|x| x.is_finite() && x.abs() <= 1e30) {
        return Err(format!("expected a finite vector in {dim} dimensions"));
    }
    Ok(DVec3::new(
        v[0],
        v[1],
        v.get(2).copied().unwrap_or_default(),
    ))
}

impl Measure {
    fn ids(&self) -> &[String] {
        match self {
            Self::Distance { points } | Self::Offset { points, .. } => points,
            Self::Target { point, .. }
            | Self::ClipDrift { point }
            | Self::BaselineDrift { point }
            | Self::Travel { point, .. } => std::slice::from_ref(point),
            Self::Path { points } => points,
            Self::Seam { .. } => &[],
            Self::Angle { points } | Self::Area { points } | Self::SignedArea { points, .. } => {
                points
            }
            Self::Clearance { points }
            | Self::Proportion { points }
            | Self::SignedVolume { points } => points,
        }
    }
}

pub(super) struct Row<'a> {
    pub constraint: &'a Constraint,
    pub time_ms: u32,
    frame: usize,
    reference: Option<usize>,
    travel: Option<usize>,
    indices: Vec<usize>,
    seam: Option<usize>,
    direction: DVec3,
}

pub(super) struct Metrics<'a> {
    pub rows: Vec<Row<'a>>,
    pub work: u64,
}

#[derive(Debug, Clone, Copy, Serialize)]
pub(super) struct Reading {
    pub observed: Option<f64>,
    pub reference: Option<f64>,
    pub value: Option<f64>,
    pub residual: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unknown: Option<&'static str>,
}

impl<'a> Metrics<'a> {
    pub fn new(req: &'a Request, layout: &Layout) -> Result<Self, String> {
        let at = |t: u32| {
            req.times_ms
                .binary_search(&t)
                .map_err(|_| format!("time {t} ms missing in times_ms"))
        };
        let mut ids = BTreeSet::new();
        let mut rows = Vec::new();
        let mut work = 0u64;
        for c in &req.constraints {
            name(&c.id)?;
            if !ids.insert(&c.id) {
                return Err(format!("duplicate constraint {}", c.id));
            }
            if !c.range.iter().all(|x| x.is_finite() && x.abs() <= 1e100)
                || c.range[0] > c.range[1]
                || !(1e-30..=1e30).contains(&c.scale)
                || !(1e-6..=1e6).contains(&c.weight)
            {
                return Err(format!(
                    "{} needs an ordered interval, positive scale and weight",
                    c.id
                ));
            }
            let markers = c.measure.ids();
            if matches!(&c.measure, Measure::Path { .. }) && !(2..=128).contains(&markers.len()) {
                return Err("a path needs 2..128 named points".into());
            }
            let indices = markers
                .iter()
                .map(|id| {
                    layout
                        .index
                        .get(id)
                        .copied()
                        .ok_or_else(|| format!("unknown landmark {id} in {}", c.id))
                })
                .collect::<Result<Vec<_>, _>>()?;
            let seam = match &c.measure {
                Measure::Seam { canvas, seam, .. } => Some(
                    *layout
                        .seams
                        .get(&(canvas.clone(), seam.clone()))
                        .ok_or_else(|| format!("unknown seam {canvas}/{seam}"))?,
                ),
                _ => None,
            };
            let dimension = if seam.is_some() {
                2
            } else {
                layout.dimension(&indices)?
            };
            let mut travel = None;
            let direction = match &c.measure {
                Measure::Offset { axis, .. } => vector(axis, dimension)?
                    .try_normalize()
                    .ok_or("offset axis is degenerate")?,
                Measure::Target { target, .. } => vector(target, dimension)?,
                Measure::SignedArea { normal, .. } => match (dimension, normal) {
                    (2, None) => DVec3::Z,
                    (3, Some(n)) => vector(n, 3)?
                        .try_normalize()
                        .ok_or("area normal is degenerate")?,
                    _ => return Err("give a fixed signed_area normal only in 3D".into()),
                },
                Measure::SignedVolume { .. } if dimension != 3 => {
                    return Err("oriented volume needs 3D points".into())
                }
                Measure::Travel { from_ms, .. } => {
                    travel = Some(at(*from_ms)?);
                    DVec3::ZERO
                }
                _ => DVec3::ZERO,
            };
            let drift = matches!(&c.measure, Measure::ClipDrift { .. });
            if drift || c.relative.is_some_and(Relative::original) {
                if indices.is_empty()
                    || indices.iter().any(|&i| layout.groups[i] >= req.poses.len())
                {
                    return Err(format!(
                        "{} needs unforced pose markers for the clip reference",
                        c.id
                    ));
                }
                if drift && c.relative.is_some_and(Relative::original) {
                    return Err("clip_drift already uses the unforced clip".into());
                }
            }
            let baseline_drift = matches!(&c.measure, Measure::BaselineDrift { .. });
            let relative_to_baseline = c.relative.is_some_and(Relative::baseline);
            if (baseline_drift || relative_to_baseline) && req.baseline.is_none() {
                return Err(format!("{} needs an explicit baseline", c.id));
            }
            if baseline_drift && relative_to_baseline {
                return Err("baseline_drift already uses the explicit baseline".into());
            }
            let reference = match c.relative {
                Some(Relative::Change { from_ms } | Relative::Ratio { from_ms }) => {
                    Some(at(from_ms)?)
                }
                Some(
                    Relative::BaselineChange { from_ms } | Relative::BaselineRatio { from_ms },
                ) => from_ms.map(at).transpose()?,
                _ => None,
            };
            let times = if c.times_ms.is_empty() {
                &req.times_ms
            } else {
                &c.times_ms
            };
            if !times.windows(2).all(|ts| ts[0] < ts[1]) {
                return Err("constraint times_ms must be strictly increasing".into());
            }
            for &time_ms in times {
                if rows.len() >= 8192 {
                    return Err("at most 8192 constraint-time pairs".into());
                }
                rows.push(Row {
                    constraint: c,
                    time_ms,
                    frame: at(time_ms)?,
                    reference,
                    travel,
                    seam,
                    indices: indices.clone(),
                    direction,
                });
                work += (indices.len() as u64 + 3) * if c.relative.is_some() { 2 } else { 1 };
            }
        }
        Ok(Self { rows, work })
    }

    pub fn evaluate(&self, frames: &[Frame], clip: &[Frame], baseline: &[Frame]) -> Vec<Reading> {
        self.rows
            .iter()
            .map(|row| row.read(frames, clip, baseline))
            .collect()
    }
}

fn point(frame: &Frame, marker: usize) -> Option<DVec3> {
    frame.points.get(marker).copied().flatten()
}

impl Row<'_> {
    /// Expose the signed vector behind an absolute point target. Distance
    /// alone loses the directions tangent to its level set.
    pub(super) fn target_delta(&self, frames: &[Frame]) -> Option<(DVec3, usize)> {
        let Measure::Target { target, .. } = &self.constraint.measure else {
            return None;
        };
        if self.constraint.relative.is_some()
            || self.constraint.range[0] > 0.
            || self.constraint.range[1] < 0.
        {
            return None;
        }
        Some((
            point(frames.get(self.frame)?, self.indices[0])? - self.direction,
            target.len(),
        ))
    }

    fn measure(
        &self,
        frames: &[Frame],
        index: usize,
        clip: &[Frame],
        baseline: &[Frame],
    ) -> Result<Sample, &'static str> {
        let frame = frames.get(index).ok_or("missing_reference")?;
        let get = |i: usize| point(frame, self.indices[i]).ok_or("missing_marker");
        if let Measure::Seam { field, .. } = &self.constraint.measure {
            let d = frame
                .seams
                .get(self.seam.ok_or("missing_seam")?)
                .and_then(Option::as_ref)
                .ok_or("missing_seam")?;
            return Sample::new(
                match field {
                    SeamField::PreJoinGap => d.pre_join_gap_px,
                    SeamField::MaxAdjustment => d.max_adjustment_px,
                    SeamField::MaxGap => d.max_gap_px,
                },
                0.,
            );
        }
        let a = get(0)?;
        let value = match &self.constraint.measure {
            Measure::Seam { .. } => return Err("missing_seam"),
            Measure::Distance { .. } => a.distance(get(1)?),
            Measure::ClipDrift { .. } => a.distance(
                clip.get(index)
                    .and_then(|f| point(f, self.indices[0]))
                    .ok_or("missing_clip_origin")?,
            ),
            Measure::BaselineDrift { .. } => a.distance(
                baseline
                    .get(index)
                    .and_then(|f| point(f, self.indices[0]))
                    .ok_or("missing_baseline_origin")?,
            ),
            Measure::Target { .. } => a.distance(self.direction),
            Measure::Offset { .. } => (get(1)? - a).dot(self.direction),
            Measure::Path { .. } => {
                let mut total = 0.;
                let mut prev = a;
                for i in 1..self.indices.len() {
                    let next = get(i)?;
                    total += next.distance(prev);
                    prev = next;
                }
                total
            }
            Measure::Angle { .. } => {
                let b = get(1)?;
                geometry::angle(a - b, get(2)? - b)?
            }
            Measure::Clearance { .. } => geometry::clearance(a, get(1)?, get(2)?, get(3)?)?,
            Measure::Proportion { .. } => {
                let numerator = a.distance(get(1)?);
                Sample::new(get(2)?.distance(get(3)?), 0.)?.divide(numerator)?
            }
            Measure::Area { .. } => return geometry::area(get(1)? - a, get(2)? - a, None),
            Measure::SignedArea { .. } => {
                return geometry::area(get(1)? - a, get(2)? - a, Some(self.direction));
            }
            Measure::SignedVolume { .. } => {
                return geometry::volume(get(1)? - a, get(2)? - a, get(3)? - a);
            }
            Measure::Travel { .. } => {
                let base = frames
                    .get(self.travel.ok_or("missing_time")?)
                    .ok_or("missing_travel_origin")?;
                a.distance(point(base, self.indices[0]).ok_or("missing_travel_origin")?)
            }
        };
        Sample::new(value, 0.)
    }

    fn read(&self, frames: &[Frame], clip: &[Frame], baseline: &[Frame]) -> Reading {
        let c = self.constraint;
        let raw = self
            .measure(frames, self.frame, clip, baseline)
            .map(|m| m.value);
        let base = match c.relative {
            Some(r) if r.original() => Some(self.measure(clip, self.frame, clip, baseline)),
            Some(r) if r.baseline() => {
                let index = self.reference.unwrap_or(self.frame);
                Some(if index < baseline.len() {
                    self.measure(baseline, index, clip, baseline)
                } else {
                    Err("missing_baseline")
                })
            }
            Some(_) => self
                .reference
                .map(|i| self.measure(frames, i, clip, baseline)),
            None => None,
        };
        let mut reading = Reading {
            observed: raw.ok(),
            reference: base.and_then(Result::ok).map(|m| m.value),
            value: None,
            residual: None,
            unknown: None,
        };
        let comparison = raw.and_then(|v| match (c.relative, base) {
            (None, _) => Ok(v),
            (
                Some(
                    Relative::Change { .. }
                    | Relative::ClipChange {}
                    | Relative::BaselineChange { .. },
                ),
                Some(reference),
            ) => Ok(v - reference?.value),
            (
                Some(
                    Relative::Ratio { .. }
                    | Relative::ClipRatio {}
                    | Relative::BaselineRatio { .. },
                ),
                Some(reference),
            ) => reference?.divide(v),
            _ => Err("missing_reference"),
        });
        match comparison {
            Err(reason) => reading.unknown = Some(reason),
            Ok(v) if !v.is_finite() => reading.unknown = Some("measurement_overflow"),
            Ok(v) => {
                reading.value = Some(v);
                let diff = v - v.clamp(c.range[0], c.range[1]);
                let residual = diff / c.scale * c.weight.sqrt();
                if !residual.is_finite() || residual.abs() > 1e100 || (diff != 0. && residual == 0.)
                {
                    reading.unknown = Some("unsafe_scaling");
                } else {
                    reading.residual = Some(residual);
                }
            }
        }
        reading
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_flat_clip_retains_measured_values_but_cannot_certify_a_ratio() {
        let frame = |height: f64| Frame {
            points: vec![
                Some(DVec3::ZERO),
                Some(DVec3::X),
                Some(DVec3::Y),
                Some(DVec3::new(0.5, 0.5, height)),
            ],
            branches: vec![],
            seams: vec![],
            issues: vec![],
            signals: Default::default(),
            warnings: vec![],
            evidence: None,
        };
        let read = |relative, height, reference| {
            let c = Constraint {
                id: "volume".into(),
                measure: Measure::SignedVolume {
                    points: ["a", "b", "c", "d"].map(String::from),
                },
                range: [0., 1.],
                scale: 1.,
                weight: 1.,
                times_ms: vec![],
                relative,
            };
            Row {
                constraint: &c,
                time_ms: 0,
                frame: 0,
                reference: None,
                travel: None,
                indices: vec![0, 1, 2, 3],
                seam: None,
                direction: DVec3::ZERO,
            }
            .read(&[frame(height)], &[frame(reference)], &[])
        };
        let small = f64::from(f32::EPSILON);
        let ratio = read(Some(Relative::ClipRatio {}), small, small);
        assert_eq!(ratio.observed, Some(small / 6.));
        assert_eq!(ratio.reference, ratio.observed);
        assert_eq!(ratio.unknown, Some("unstable_reference"));
        assert!(ratio.value.is_none() && ratio.residual.is_none());
        assert_eq!(
            read(Some(Relative::ClipChange {}), small, small).value,
            Some(0.)
        );
        assert_eq!(read(Some(Relative::ClipRatio {}), 0., 1.).value, Some(0.));
        assert_eq!(read(None, -small, 0.).value, Some(-small / 6.));
    }
}
