//! Project both the zero-thickness section and the band used to select samples.
use crate::shape_math::{shell::Shell, source::Point};
use glam::{DMat3, DVec3};
use serde::Serialize;
use serde_json::{json, Value};

#[derive(Serialize)]
pub(super) struct Span {
    yaw_deg: f64,
    range: [f64; 2],
    width: f64,
    // Preserve the unshifted support for differences even when the output
    // coordinates are too far from the section origin to resolve both ends.
    #[serde(skip)]
    center: DVec3,
    #[serde(skip)]
    support: [f64; 2],
}

pub(super) struct Section {
    center: DVec3,
    relative_center: DVec3,
    normal: DVec3,
    stretch: DMat3,
    levels: [f64; 2],
}

impl Section {
    pub fn at(
        shell: &Shell,
        origin: DVec3,
        axis: DVec3,
        offset: f64,
        half_width: f64,
    ) -> Result<Option<Self>, String> {
        // The two bounding planes become parallel cuts through the unit sphere.
        let plane = shell.stretch.transpose() * axis;
        let scale = shell.support(axis);
        let normal = plane / scale;
        if !offset.is_finite() {
            return Err("invalid reference slice".into());
        }
        let lo = (offset - half_width) / scale;
        let hi = (offset + half_width) / scale;
        if lo > 1. + 1e-12 || hi < -1. - 1e-12 {
            return Ok(None);
        }
        Ok(Some(Self {
            center: shell.center,
            relative_center: shell.center - origin,
            normal,
            stretch: shell.stretch,
            levels: [lo.clamp(-1., 1.), hi.clamp(-1., 1.)],
        }))
    }

    pub fn project(&self, h: DVec3, yaw: f64) -> Result<Span, String> {
        let direction = self.stretch.transpose() * h;
        let along = self.normal.dot(direction);
        let across = (direction - self.normal * along).length();
        // At height z the extrema are along*z ± across*sqrt(1-z²).
        // The unconstrained left/right supports can occur at different heights.
        let [lo, hi] = self.levels;
        let level = along / direction.length();
        let left = (-level).clamp(lo, hi);
        let right = level.clamp(lo, hi);
        let half = |z: f64| across * ((1. + z) * (1. - z)).sqrt();
        let (l, r) = (half(left), half(right));
        let mid = self.relative_center.dot(h);
        let support = [along * left - l, along * right + r];
        let range = support.map(|s| mid + s);
        let width = along * (right - left) + (l + r);
        if !width.is_finite() || !range.iter().all(|v| v.is_finite()) {
            return Err("non-finite reference span".into());
        }
        Ok(Span {
            yaw_deg: yaw,
            range,
            width,
            center: self.center,
            support,
        })
    }
}

pub(super) fn measure(
    band: &[&Point<'_>],
    origin: DVec3,
    h: DVec3,
    d: DVec3,
    yaw: f64,
    discs: bool,
    reference_band: Option<&Span>,
) -> Result<Value, String> {
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    let (mut back, mut front) = (lo, hi);
    let (mut left, mut right) = (band[0], band[0]);
    let mut intervals = Vec::new();
    // Use one local pivot for all extrema, width and interval comparisons.
    // Subtracting a distant user origin from every point can erase a span.
    let pivot = band[0].p;
    let offset = pivot - origin;
    let horizontal = h.dot(offset);
    let depth = d.dot(offset);
    for &point in band {
        let v = point.p - pivot;
        let u = h.dot(v);
        let z = d.dot(v);
        if u < lo {
            lo = u;
            left = point;
        }
        if u > hi {
            hi = u;
            right = point;
        }
        back = back.min(z);
        front = front.max(z);
        if discs {
            // Extent of a circular disc projected onto the horizontal axis.
            let half = point.radius * h.cross(point.n).length();
            intervals.push((u - half, u + half));
        }
    }
    let range = [horizontal + lo, horizontal + hi];
    let depth_range = [depth + back, depth + front];
    if !(hi - lo).is_finite()
        || !(front - back).is_finite()
        || !range.iter().chain(&depth_range).all(|v| v.is_finite())
    {
        return Err("non-finite section span".into());
    }
    let mut result = json!({"yaw_deg":yaw,"width":hi-lo,"range":range,
        "depth_range":depth_range,"limits":[left.id,right.id],
        "limit_patches":[left.patch,right.patch]});
    if let Some(model) = reference_band {
        let delta = [
            h.dot(left.p - model.center) - model.support[0],
            h.dot(right.p - model.center) - model.support[1],
        ];
        if !delta.iter().all(|x| x.is_finite()) {
            return Err("non-finite section difference".into());
        }
        result["band_delta"] = json!({"range":delta,"width":hi-lo-model.width});
    }
    if discs {
        intervals.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        let (start, mut end) = intervals[0];
        let mut run_start = start;
        let mut covered = 0.;
        let mut runs = 1usize;
        let mut largest: Option<[f64; 2]> = None;
        for (a, b) in intervals.into_iter().skip(1) {
            if a > end {
                let size = a - end;
                covered += end - run_start;
                run_start = a;
                runs += 1;
                if largest.is_none_or(|[l, r]| size > r - l) {
                    largest = Some([end, a]);
                }
            }
            end = end.max(b);
        }
        let width = end - start;
        covered += end - run_start;
        let range = [horizontal + start, horizontal + end];
        if !width.is_finite() || !range.iter().all(|v| v.is_finite()) {
            return Err("non-finite disc support".into());
        }
        let largest = largest.map(|gap| gap.map(|v| horizontal + v));
        result["disc_support"] = json!({"range":range,"width":width,"runs":runs,
            "covered_width":covered.min(width),"largest_gap":largest});
    }
    Ok(result)
}
