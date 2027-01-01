//! Balanced spatial partition for exact nearest centers within a finite work budget.
//! Indices are internal to this product only. Reports carry source markers instead.
use super::Deviation;
use glam::{DVec3, Vec3};

#[derive(Clone, Copy)]
pub(super) struct Point {
    pub index: u32,
    pub center: Vec3,
}

// Split a mutable slice around the exact median. A point index breaks ties
// deterministically on planar rows and quantized coordinates.
fn partition(points: &mut [Point], axes: &[usize], level: usize) {
    if points.len() < 2 {
        return;
    }
    let axis = axes[level];
    let (before, _, after) = points.select_nth_unstable_by(points.len() / 2, |a, b| {
        a.center[axis]
            .total_cmp(&b.center[axis])
            .then(a.index.cmp(&b.index))
    });
    let next = (level + 1) % axes.len();
    partition(before, axes, next);
    partition(after, axes, next);
}

struct Search<'a> {
    axes: &'a [usize],
    target: Vec3,
    squared: f64,
    best: Point,
}

impl Search<'_> {
    fn visit(
        &mut self,
        points: &[Point],
        level: usize,
        mut separation: DVec3,
        remaining: &mut usize,
    ) -> Result<(), String> {
        if points.is_empty() {
            return Ok(());
        }
        *remaining = remaining.checked_sub(1).ok_or(
            "posed nearest-center budget exhausted; select a smaller patch or fewer times",
        )?;
        let mid = points.len() / 2;
        let p = points[mid];
        let delta = self.target.as_dvec3() - p.center.as_dvec3();
        let squared = delta.length_squared();
        if (squared, p.index) < (self.squared, self.best.index) {
            self.squared = squared;
            self.best = p;
        }
        if points.len() == 1 {
            return Ok(());
        }
        let axis = self.axes[level];
        let (left, right) = (&points[..mid], &points[mid + 1..]);
        let (near, far) = if delta[axis] < 0. {
            (left, right)
        } else {
            (right, left)
        };
        let next = (level + 1) % self.axes.len();
        self.visit(near, next, separation, remaining)?;
        // The far cell tightens this dimension while retaining its ancestors'
        // bounds on the other two. Include ties for stable witnesses.
        separation[axis] = delta[axis];
        if separation.length_squared() <= self.squared {
            self.visit(far, next, separation, remaining)?;
        }
        Ok(())
    }
}

pub(super) struct Pair {
    pub first: Point,
    pub second: Point,
    pub distance: f64,
    pub median: f64,
    pub p95: f64,
    pub maximum: f64,
    pub farthest: (Point, Point),
    pub error: Option<Deviation>,
}

pub(super) fn measure(
    first: &[Point],
    second: &mut [Point],
    expected: Option<f64>,
    tolerance: Option<f64>,
    remaining: &mut usize,
) -> Result<Pair, String> {
    let (&a, &b) = first
        .first()
        .zip(second.first())
        .ok_or("expected nonempty selections")?;
    // A plane or seam should not spend a third of the splits on a constant
    // coordinate. Collapse coincident targets only for lookup, never counts.
    let axes: Vec<_> = (0..3)
        .filter(|&axis| second.iter().any(|p| p.center[axis] != b.center[axis]))
        .collect();
    let targets = if axes.is_empty() {
        std::slice::from_ref(second.iter().min_by_key(|p| p.index).unwrap_or(&b))
    } else {
        partition(second, &axes, 0);
        &second[..]
    };
    let mut best = (f64::INFINITY, a, b);
    let mut worst = (f64::NEG_INFINITY, a, b);
    let mut distances = Vec::with_capacity(first.len());
    for &p in first {
        let mut search = Search {
            axes: &axes,
            target: p.center,
            squared: f64::INFINITY,
            best: b,
        };
        let mut separation = p.center.as_dvec3() - b.center.as_dvec3();
        for &axis in &axes {
            separation[axis] = 0.;
        }
        search.visit(targets, 0, separation, remaining)?;
        if (search.squared, p.index, search.best.index) < (best.0, best.1.index, best.2.index) {
            best = (search.squared, p, search.best);
        }
        // In the reverse pass, the first slice has already been partitioned.
        if search.squared > worst.0 || (search.squared == worst.0 && p.index < worst.1.index) {
            worst = (search.squared, p, search.best);
        }
        distances.push(search.squared.sqrt());
    }
    distances.sort_unstable_by(f64::total_cmp);
    let rank = |percent: usize| distances[(distances.len() * percent).div_ceil(100) - 1];
    let error = expected.map(|target| {
        let mut mean = 0.;
        let mut max = 0_f64;
        let mut outside = 0usize;
        for (i, &distance) in distances.iter().enumerate() {
            let absolute = (distance - target).abs();
            // A finite target need not have a representable square or sum.
            mean += (absolute - mean) / (i + 1) as f64;
            max = max.max(absolute);
            outside += usize::from(tolerance.is_some_and(|v| absolute > v));
        }
        Deviation {
            mean_absolute_error: mean,
            max_absolute_error: max,
            outside_tolerance: tolerance.map(|_| outside),
            outside_fraction: tolerance.map(|_| outside as f64 / distances.len() as f64),
        }
    });
    Ok(Pair {
        first: best.1,
        second: best.2,
        distance: best.0.sqrt(),
        median: rank(50),
        p95: rank(95),
        maximum: worst.0.sqrt(),
        farthest: (worst.1, worst.2),
        error,
    })
}
