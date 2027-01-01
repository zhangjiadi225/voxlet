//! Virtual markers share the coordinate system and visibility of one binding.
//! Form them after posing, projection and the final seam solve. Never silently
//! reweight the visible subset of a partially missing shape.
use super::{name, Binding, Layout, Request};
use glam::DVec3;

pub(super) struct Center {
    members: Vec<(usize, f64)>,
    total: f64,
}

#[derive(Default)]
struct Sum {
    high: f64,
    low: f64,
}

impl Sum {
    fn add(&mut self, term: f64) {
        let next = self.high + term;
        self.low += if self.high.abs() >= term.abs() {
            (self.high - next) + term
        } else {
            (term - next) + self.high
        };
        self.high = next;
    }

    fn value(self) -> f64 {
        self.high + self.low
    }
}

impl Center {
    fn new(mut members: Vec<(usize, f64)>) -> Option<Self> {
        if members.iter().any(|&(_, w)| !w.is_finite() || w <= 0.) {
            return None;
        }
        // Rescaling by a common power of two preserves relative weights even
        // when a positive and a negative product will almost cancel. Round
        // the final quotient, not each member's normalized weight.
        let largest = members.iter().map(|&(_, w)| w).fold(0., f64::max);
        let exponent = largest.to_bits() & f64::INFINITY.to_bits();
        let unit = f64::from_bits(exponent).max(f64::MIN_POSITIVE);
        let mut total = Sum::default();
        for (_, w) in &mut members {
            *w /= unit;
            total.add(*w);
        }
        let total = total.value();
        if total == 0. || members.iter().any(|&(_, w)| w / total == 0.) {
            return None;
        }
        Some(Self { members, total })
    }

    pub fn position(&self, points: &[Option<DVec3>]) -> Option<DVec3> {
        let mut lo = DVec3::splat(f64::INFINITY);
        let mut hi = DVec3::splat(f64::NEG_INFINITY);
        for &(i, _) in &self.members {
            let point = points[i]?;
            if !point.is_finite() {
                return None;
            }
            lo = lo.min(point);
            hi = hi.max(point);
        }
        // A distant first member can wipe out a tiny offset at the origin.
        // The point of the box nearest zero preserves local offsets on each
        // side and uses unshifted coordinates wherever signs differ.
        let origin = DVec3::ZERO.clamp(lo, hi);
        let mut sums: [Sum; 3] = Default::default();
        for &(i, w) in &self.members {
            for (sum, x) in sums.iter_mut().zip((points[i]? - origin).to_array()) {
                let product = x * w;
                sum.add(product);
                sum.low += x.mul_add(w, -product);
            }
        }
        Some(origin + DVec3::from_array(sums.map(Sum::value)) / self.total)
    }

    pub fn work(&self) -> u64 {
        4 * self.members.len() as u64
    }
}

impl Layout {
    pub(super) fn centers(
        &mut self,
        input: &Request,
        bindings: &mut [Binding],
    ) -> Result<Vec<Center>, String> {
        let physical = self.ids.len();
        let mut centers = Vec::new();
        for (id, weights) in &input.centroids {
            name(id)?;
            if self.index.contains_key(id) {
                return Err(format!("duplicate marker {id}"));
            }
            if !(2..=128).contains(&weights.len()) {
                return Err(format!("{id}: a centroid needs 2..128 weighted markers"));
            }
            let mut members = Vec::new();
            for (point, &weight) in weights {
                let &i = self
                    .index
                    .get(point)
                    .filter(|&&i| i < physical)
                    .ok_or_else(|| format!("{id}: expected a direct marker {point}"))?;
                members.push((i, weight));
            }
            let first = members[0].0;
            let owner = self.groups[first];
            if members.iter().any(|&(i, _)| self.groups[i] != owner) {
                return Err(format!(
                    "{id}: centroid markers must belong to the same pose or sheet"
                ));
            }
            let center = Center::new(members)
                .ok_or_else(|| format!("{id}: expected positive centroid weights"))?;
            self.index.insert(id.clone(), self.ids.len());
            self.ids.push(id.clone());
            self.groups.push(owner);
            self.dimensions.push(self.dimensions[first]);
            self.spaces.push(self.spaces[first]);
            bindings[owner].centroids.push(id.clone());
            centers.push(center);
        }
        Ok(centers)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_member_keeps_the_entire_center_unknown() {
        let center = Center::new(vec![(0, 0.75), (1, 0.25)]).unwrap();
        assert!(center.position(&[Some(DVec3::X), None]).is_none());
        assert!(center.position(&[None, Some(DVec3::X)]).is_none());
    }

    #[test]
    fn a_distant_light_marker_does_not_erase_a_unit_after_renaming() {
        let far = 2_f64.powi(60);
        let points = [Some(DVec3::X * far), Some(DVec3::ZERO)];
        for weights in [vec![(0, 1.), (1, far)], vec![(1, far), (0, 1.)]] {
            let center = Center::new(weights).unwrap();
            assert_eq!(center.position(&points), Some(DVec3::X));
        }
    }

    #[test]
    fn opposed_products_preserve_the_small_member_and_the_common_translation() {
        let far = 2_f64.powi(60);
        let points = [
            Some(DVec3::new(far, far, -far)),
            Some(DVec3::new(5., far + 2560., -far + 2560.)),
            Some(DVec3::new(-3. * far, far, -far)),
        ];
        for weights in [
            vec![(0, 3.), (1, 1.), (2, 1.)],
            vec![(1, 1.), (2, 1.), (0, 3.)],
        ] {
            let center = Center::new(weights).unwrap();
            assert_eq!(
                center.position(&points),
                Some(DVec3::new(1., far + 512., -far + 512.))
            );
        }
    }
}
