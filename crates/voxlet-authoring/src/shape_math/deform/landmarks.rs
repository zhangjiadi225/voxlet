//! Interpolate authored local displacements. Compact support keeps distant tissue fixed.
use crate::shape_math::{profile::outer, source::vec};
use glam::{DMat3, DVec3};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Control {
    pub from: [f64; 3],
    pub to: [f64; 3],
}

pub(super) struct Interpolant {
    centers: Vec<DVec3>,
    weights: Vec<DVec3>,
    radius: f64,
}

fn kernel(r: f64) -> f64 {
    (1. - r).max(0.).powi(4) * (4. * r + 1.)
}

impl Interpolant {
    pub fn new(controls: &[Control], radius: f64) -> Result<Self, String> {
        let n = controls.len();
        if !(1..=128).contains(&n) || !radius.is_finite() || radius <= 0. {
            return Err(
                "landmarks need 1..128 distinct controls and a positive support radius".into(),
            );
        }
        let centers = controls
            .iter()
            .map(|c| vec(c.from))
            .collect::<Result<Vec<_>, _>>()?;
        let mut weights = controls
            .iter()
            .zip(&centers)
            .map(|(c, &p)| Ok(vec(c.to)? - p))
            .collect::<Result<Vec<_>, String>>()?;
        // A common radius makes this a symmetric positive definite Gram matrix.
        // Factor once and solve all three displacement components together.
        let mut l = vec![0_f64; n * n];
        for i in 0..n {
            for j in 0..=i {
                let r = centers[i].distance(centers[j]) / radius;
                let sum = (0..j).map(|k| l[i * n + k] * l[j * n + k]).sum::<f64>();
                let d = kernel(r) - sum;
                if i == j {
                    if !d.is_finite() || d <= 1e-10 {
                        return Err(format!("ill-conditioned landmark {i}: separate coincident controls or reduce radius"));
                    }
                    l[i * n + i] = d.sqrt();
                } else {
                    l[i * n + j] = d / l[j * n + j];
                }
            }
            let previous = (0..i).map(|j| weights[j] * l[i * n + j]).sum::<DVec3>();
            weights[i] = (weights[i] - previous) / l[i * n + i];
        }
        for i in (0..n).rev() {
            let later = ((i + 1)..n)
                .map(|j| weights[j] * l[j * n + i])
                .sum::<DVec3>();
            weights[i] = (weights[i] - later) / l[i * n + i];
            if !weights[i].is_finite() {
                return Err("invalid landmark weights".into());
            }
        }
        Ok(Self {
            centers,
            weights,
            radius,
        })
    }

    pub fn supports(&self) -> impl Iterator<Item = (DVec3, f64)> + '_ {
        self.centers.iter().map(|&center| (center, self.radius))
    }

    pub fn crossings(&self, from: DVec3, to: DVec3, out: &mut Vec<f64>) {
        for &center in &self.centers {
            super::field::support_events(
                (from - center) / self.radius,
                (to - center) / self.radius,
                out,
            );
        }
    }

    pub fn displacement(&self, p: DVec3) -> (DVec3, DMat3) {
        let mut delta = DVec3::ZERO;
        let mut derivative = DMat3::ZERO;
        for (&c, &w) in self.centers.iter().zip(&self.weights) {
            let u = (p - c) / self.radius;
            let r = u.length();
            if r >= 1. {
                continue;
            }
            delta += w * kernel(r);
            let gradient = u * (-20. * (1. - r).powi(3) / self.radius);
            derivative += outer(w, gradient);
        }
        (delta, derivative)
    }
}
