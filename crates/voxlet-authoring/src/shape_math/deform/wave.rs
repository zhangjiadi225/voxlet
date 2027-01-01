//! A travelling transverse displacement, relative to the authored phase at
//! parameter zero. A whole number of cycles has an exact zero end delta.
use crate::shape_math::{
    linalg::outer,
    source::{unit, vec},
};
use glam::{DMat3, DVec3};
use std::f64::consts::TAU;

pub(super) struct Wave {
    origin: DVec3,
    axis: DVec3,
    transverse: DVec3,
    amplitude: f64,
    wavelength: f64,
    frequency: f64,
    cycles: f64,
    phase: f64,
}

impl Wave {
    pub fn new(
        origin: [f64; 3],
        axis: [f64; 3],
        direction: [f64; 3],
        amplitude: f64,
        wavelength: f64,
        cycles: f64,
        phase_deg: f64,
    ) -> Result<Self, String> {
        let axis = unit(axis)?;
        let direction = unit(direction)?;
        let transverse = direction - axis * direction.dot(axis);
        if transverse.length_squared() < 1e-12 {
            return Err("wave direction must have a transverse component".into());
        }
        let frequency = TAU / wavelength;
        if !(amplitude.is_finite()
            && wavelength.is_finite()
            && wavelength > 0.
            && frequency.is_finite()
            && (TAU * cycles).is_finite()
            && cycles != 0.
            && phase_deg.is_finite())
        {
            return Err("wave requires finite amplitude and phase, positive wavelength and nonzero finite cycles".into());
        }
        Ok(Self {
            origin: vec(origin)?,
            axis,
            transverse: transverse.normalize(),
            amplitude,
            wavelength,
            frequency,
            cycles,
            phase: (phase_deg % 360.).to_radians(),
        })
    }

    pub fn idle(&self) -> bool {
        self.amplitude == 0.
    }
    pub fn temporal_phase(&self, t: f64) -> f64 {
        TAU * self.cycles * t
    }
    pub fn spatial_change(&self, a: DVec3, b: DVec3) -> f64 {
        (self.frequency * self.axis.dot(b - a)).abs()
    }

    fn spatial_phase(&self, p: DVec3) -> f64 {
        // Keep the usual dot product for well-resolved local coordinates.
        // Switch before rounding a projected term costs a half f32 epsilon
        // of a cycle, even when the final dot product is very small.
        let scale = self.axis.abs().dot(p.abs() + self.origin.abs());
        if scale * f64::EPSILON <= 0.5 * f64::from(f32::EPSILON) * self.wavelength {
            return (self.axis.dot(p - self.origin) % self.wavelength) * self.frequency;
        }
        // Reduce the two origins independently in cycles. The fused residual
        // restores the low bits of each product before adding its remainder.
        let mut cycles = 0.;
        for i in 0..3 {
            let n = self.axis[i];
            for x in [p[i], -self.origin[i]] {
                let hi = n * x;
                let lo = n.mul_add(x, -hi);
                cycles += (hi % self.wavelength) / self.wavelength;
                cycles += (lo % self.wavelength) / self.wavelength;
            }
        }
        TAU * (cycles % 1.)
    }

    pub fn map(&self, p: DVec3, t: f64, w: f64, dw: DVec3) -> Result<(DVec3, DMat3), String> {
        // sin(theta - tau) - sin(theta) evaluated without cancellation near
        // the rest phase. Reduce only the trigonometric argument, never the
        // phase sample used by the anti-aliasing logic.
        let half = std::f64::consts::PI * ((self.cycles * t) % 1.);
        if half == 0. || self.idle() {
            return Ok((p, DMat3::IDENTITY));
        }
        let angle = self.spatial_phase(p);
        if !angle.is_finite() {
            return Err(
                "wave phase cannot resolve a period; move origin closer or increase wavelength"
                    .into(),
            );
        }
        let (s, c) = (angle + self.phase - half).sin_cos();
        let scale = 2. * self.amplitude * half.sin();
        let offset = -scale * c;
        let grad = offset * dw + (scale * w * self.frequency * s) * self.axis;
        Ok((
            p + self.transverse * (w * offset),
            DMat3::IDENTITY + outer(self.transverse, grad),
        ))
    }
}
