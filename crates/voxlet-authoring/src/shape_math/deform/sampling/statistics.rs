//! Retain statistics over the same probes as the interpolation errors.
//! Each span owns one aggregate and releases it if adaptive splitting replaces it.
use super::{quality::Stretch, Point, Sample};

pub(in crate::shape_math::deform) struct Statistics<'a> {
    pub max_shift: f64,
    pub min_det: f64,
    pub max_det: f64,
    pub worst_stretch: Option<Stretch<'a>>,
}

impl Default for Statistics<'_> {
    fn default() -> Self {
        Self {
            max_shift: 0.,
            min_det: f64::INFINITY,
            max_det: 0.,
            worst_stretch: None,
        }
    }
}

impl<'a> Statistics<'a> {
    pub(super) fn observe(
        &mut self,
        point: &Point<'a>,
        sample: &Sample<'a>,
        t: f64,
    ) -> Result<(), String> {
        self.include(Self {
            max_shift: point.p.distance(sample.point.p),
            min_det: sample.determinant,
            max_det: sample.determinant,
            worst_stretch: Some(Stretch::observe(point, sample, t)?),
        });
        Ok(())
    }

    pub fn include(&mut self, other: Self) {
        self.max_shift = self.max_shift.max(other.max_shift);
        self.min_det = self.min_det.min(other.min_det);
        self.max_det = self.max_det.max(other.max_det);
        if let Some(stretch) = other.worst_stretch {
            if self
                .worst_stretch
                .as_ref()
                .is_none_or(|w| stretch.aspect > w.aspect)
            {
                self.worst_stretch = Some(stretch);
            }
        }
    }
}
