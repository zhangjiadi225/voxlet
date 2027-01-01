//! Two nearby *authored* material secants include changes in joint weights
//! and local offsets across the sheet. A single point's skin matrix does not.
use super::{project, Pin, Report, Sample};
use glam::DVec3;
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Debug, Serialize)]
pub struct MaterialFrame {
    pub tangent_points: [String; 2],
    #[serde(flatten)]
    pub outcome: FrameOutcome,
}

#[derive(Debug, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum FrameOutcome {
    Unobserved,
    DegenerateRest,
    DegenerateSource,
    DegenerateTarget,
    SourcePrecisionLimited,
    TargetPrecisionLimited,
    Measured {
        basis: project::TangentBasis,
        area_ratio: f64,
        /// Singular values of the map from the first triangle to the second.
        stretch: [f64; 2],
    },
}

fn area([x, y]: [DVec3; 2]) -> Option<f64> {
    let twice = x.cross(y).length();
    (twice > 8. * f64::from(f32::EPSILON) * (x.length_squared() + y.length_squared()))
        .then_some(twice)
}

// Express the input edges in an orthonormal tangent frame. Removing the
// triangular factor makes the gain independent of the chosen secant basis.
fn largest_stretch([s, t]: [DVec3; 2], src: f64, [l, m]: [DVec3; 2]) -> f64 {
    let first = s.length();
    let second = t.dot(s / first);
    let a = l / first;
    let b = (m - second * a) / (src / first);
    let (aa, bb) = (a.length_squared(), b.length_squared());
    ((aa + bb + (aa - bb).hypot(2. * a.dot(b))) * 0.5).sqrt()
}

fn supported(
    samples: [&Sample; 3],
    rest: [DVec3; 3],
    observed: [DVec3; 2],
    observed_area: f64,
) -> bool {
    // Keep each point's observed morph and skin weights fixed. Reapplying its
    // transform in f64 to the authored position isolates packing and rounding
    // error. This reference is only a check, never a replacement for playback.
    let [x, y, z] = [0, 1, 2].map(|i| {
        let sample = samples[i];
        let local = rest[i] + DVec3::from(sample.active_morph_delta);
        (sample.transform.as_dmat4() * local.extend(1.)).truncate()
    });
    let reference = [y - x, z - x];
    let Some(reference_area) = area(reference) else {
        return false;
    };
    // Compare edges so common translation cancels. Check all combinations,
    // including the short direction between two nearly parallel long edges.
    let error = [observed[0] - reference[0], observed[1] - reference[1]];
    largest_stretch(reference, reference_area, error) < 1.
        && largest_stretch(observed, observed_area, error) < 1.
}

fn measure([p, q, r]: [&Report; 3]) -> FrameOutcome {
    let (Some(a), Some(b), Some(c), Some(d), Some(e), Some(f)) = (
        &p.source, &q.source, &r.source, &p.target, &q.target, &r.target,
    ) else {
        return FrameOutcome::Unobserved;
    };
    let [Some(x), Some(y), Some(z)] = [p, q, r].map(|point| point.rest_local.map(DVec3::from))
    else {
        return FrameOutcome::Unobserved;
    };
    let rest = [x, y, z];
    if area([y - x, z - x]).is_none() {
        return FrameOutcome::DegenerateRest;
    }
    let [x, y, z, u, v, w] = [a, b, c, d, e, f].map(|s| DVec3::from(s.world));
    let source = [y - x, z - x];
    let target = [v - u, w - u];
    let Some(src) = area(source) else {
        return FrameOutcome::DegenerateSource;
    };
    let Some(dst) = area(target) else {
        return FrameOutcome::DegenerateTarget;
    };
    if !supported([a, b, c], rest, source, src) {
        return FrameOutcome::SourcePrecisionLimited;
    }
    if !supported([d, e, f], rest, target, dst) {
        return FrameOutcome::TargetPrecisionLimited;
    }
    let area_ratio = dst / src;
    let major = largest_stretch(source, src, target);
    FrameOutcome::Measured {
        basis: project::TangentBasis {
            source: source.map(|v| v.to_array()),
            target: Some(target.map(|v| v.to_array())),
            allow_reversal: false,
        },
        area_ratio,
        stretch: [area_ratio / major, major],
    }
}

pub(super) fn populate(pins: &[Pin], reports: &mut [Report]) -> Result<(), String> {
    let ids = pins
        .iter()
        .enumerate()
        .map(|(i, p)| (p.point_id.as_str(), i))
        .collect::<BTreeMap<_, _>>();
    for (i, pin) in pins.iter().enumerate() {
        let Some(pair) = &pin.tangent_points else {
            continue;
        };
        let (Some(&j), Some(&k)) = (ids.get(pair[0].as_str()), ids.get(pair[1].as_str())) else {
            return Err(format!(
                "{}: tangent_points must refer to two other requested IDs",
                pin.point_id
            ));
        };
        if i == j || i == k || j == k {
            return Err(format!(
                "{}: tangent_points require three distinct IDs",
                pin.point_id
            ));
        }
        let outcome = measure([&reports[i], &reports[j], &reports[k]]);
        let report = &mut reports[i];
        if let FrameOutcome::Measured { basis, .. } = &outcome {
            if let Some(binding) = &mut report.binding {
                binding.tangent_basis = Some(basis.clone());
            }
        } else {
            // Do not silently switch to a constant on-screen residual.
            report.binding = None;
        }
        report.material_frame = Some(MaterialFrame {
            tangent_points: pair.clone(),
            outcome,
        });
    }
    Ok(())
}
