//! Integrate a strongly minified fragment in the source grid. Clip a
//! horizontal strip first, so a diagonal footprint visits just its own cells.
use super::{charge, Domain, Image, Ink};
use glam::DVec2;

pub(super) struct Texture<'a> {
    pub image: &'a Image,
    pub domain: &'a Domain,
    pub label: u16,
}

type Triangle = [DVec2; 3];

// A destination square clipped by a target triangle and an old triangle
// has at most ten corners. A source row and column add at most four more.
#[derive(Default)]
struct Polygon {
    points: [DVec2; 14],
    len: usize,
}

impl Polygon {
    fn push(&mut self, p: DVec2) -> Result<(), String> {
        *self
            .points
            .get_mut(self.len)
            .ok_or("warp unstable texel intersection")? = p;
        self.len += 1;
        Ok(())
    }

    fn vertices(&self) -> &[DVec2] {
        &self.points[..self.len]
    }

    fn range(&self, axis: usize) -> std::ops::Range<u32> {
        let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
        for &p in self.vertices() {
            lo = lo.min(p[axis]);
            hi = hi.max(p[axis]);
        }
        lo.floor() as u32..hi.ceil() as u32
    }

    fn clip(&self, axis: usize, bound: f64, sign: f64, budget: &mut usize) -> Result<Self, String> {
        let mut out = Self::default();
        if self.len < 3 {
            return Ok(out);
        }
        charge(budget, self.len)?;
        let mut prev = self.points[self.len - 1];
        let mut d = sign * (prev[axis] - bound);
        for &p in self.vertices() {
            let e = sign * (p[axis] - bound);
            if (d < 0. && e > 0.) || (d > 0. && e < 0.) {
                let mut q = prev + (p - prev) * (d / (d - e));
                q[axis] = bound;
                out.push(q)?;
            }
            if e >= 0. {
                out.push(p)?;
            }
            prev = p;
            d = e;
        }
        Ok(out)
    }

    fn strip(&self, axis: usize, at: u32, budget: &mut usize) -> Result<Self, String> {
        self.clip(axis, f64::from(at), 1., budget)?
            .clip(axis, f64::from(at) + 1., -1., budget)
    }

    fn area(&self) -> f64 {
        if self.len < 3 {
            return 0.;
        }
        let a = self.points[0];
        let twice = self.vertices()[1..]
            .windows(2)
            .map(|p| (p[0] - a).perp_dot(p[1] - a))
            .sum::<f64>();
        0.5 * twice.abs()
    }
}

/// The ink and its support are both measured in *source* texel area. The
/// entire fragment and its old intersections share the same inverse affine map.
#[derive(Default)]
pub(super) struct Integral {
    ink: Ink,
    support: f64,
}

impl Integral {
    pub fn accumulate(&mut self, other: Self) {
        self.support += other.support;
        self.ink.combine(other.ink);
    }

    pub fn uncovered(mut self, covered: Self, area: f64) -> Option<Ink> {
        let support = self.support - covered.support;
        // Vanishing support or near-total cancellation needs a border sample.
        // Transparent but owned samples are valid support and remain transparent.
        if support <= self.support * 1e-10 || !(area / support).is_finite() {
            return None;
        }
        // Roundoff in separately clipped polygons may leave a tiny negative
        // moment or a color outside the premultiplied range.
        self.ink.alpha = (self.ink.alpha - covered.ink.alpha).clamp(0., 255. * support);
        for (c, old) in self.ink.rgb.iter_mut().zip(covered.ink.rgb) {
            *c = (*c - old).clamp(0., self.ink.alpha);
        }
        self.ink.scale(area / support);
        Some(self.ink)
    }
}

impl Texture<'_> {
    pub fn integrate(
        &self,
        src: Triangle,
        dst: Triangle,
        center: DVec2,
        local: &[DVec2],
        remaining: &mut usize,
    ) -> Result<Integral, String> {
        let [a, b, c] = dst;
        let (p, q) = (b - a, c - a);
        let det = p.perp_dot(q);
        let [base, x, y] = src;
        let (u, v) = (x - base, y - base);
        let lo = base.min(x).min(y);
        let hi = base.max(x).max(y);
        let mut corners = Polygon::default();
        for &r in local {
            let t = (center - a) + r;
            let sample = base + u * (t.perp_dot(q) / det) + v * (p.perp_dot(t) / det);
            if !sample.is_finite() {
                return Err("warp non-finite source footprint".into());
            }
            corners.push(sample.clamp(lo, hi))?;
        }
        let mut integral = Integral::default();
        for y in corners.range(1) {
            let row = corners.strip(1, y, remaining)?;
            if row.len < 3 {
                continue;
            }
            let columns = row.range(0);
            charge(remaining, columns.len())?;
            for x in columns {
                let Some(px) = self.image.read(self.domain, self.label, x as i32, y as i32) else {
                    continue;
                };
                let w = row.strip(0, x, remaining)?.area();
                integral.ink.add(px, w);
                integral.support += w;
            }
        }
        Ok(integral)
    }
}
