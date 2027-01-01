use super::{RowCoverage, Span, Strip};
use glam::DVec2;

type Polygon = Vec<DVec2>;
const MIN_AXIS_SINE: f64 = 1e-5;

pub(super) fn bounds(poly: &[DVec2], axis: DVec2) -> Span {
    let first = poly[0].dot(axis);
    poly[1..].iter().fold([first, first], |[lo, hi], p| {
        let u = p.dot(axis);
        [lo.min(u), hi.max(u)]
    })
}

pub(super) fn area(poly: &[DVec2]) -> f64 {
    let origin = poly[0];
    0.5 * poly[1..]
        .windows(2)
        .map(|pair| (pair[0] - origin).perp_dot(pair[1] - origin))
        .sum::<f64>()
}

// The seed is the parallelogram determined by two actual views. In
// particular, no arbitrary bounding box can invent the missing depth.
fn seed(a: &Strip<'_>, [x0, x1]: Span, b: &Strip<'_>) -> Polygon {
    let [y0, y1] = [b.allowed[0][0], b.allowed[b.allowed.len() - 1][1]];
    let det = a.dir.perp_dot(b.dir);
    let point = |x, y| DVec2::new(b.dir.y * x - a.dir.y * y, a.dir.x * y - b.dir.x * x) / det;
    let mut ring = vec![point(x0, y0), point(x1, y0), point(x1, y1), point(x0, y1)];
    if det < 0. {
        ring.reverse();
    }
    ring
}

fn cut(poly: &[DVec2], axis: DVec2, limit: f64) -> Polygon {
    let mut out = Vec::with_capacity(poly.len() + 1);
    let mut a = poly[poly.len() - 1];
    let mut da = a.dot(axis) - limit;
    for &b in poly {
        let db = b.dot(axis) - limit;
        if (da > 0. && db < 0.) || (da < 0. && db > 0.) {
            out.push(a.lerp(b, da / (da - db)));
        }
        if db <= 0. {
            out.push(b);
        }
        a = b;
        da = db;
    }
    out
}

fn intersect_band(poly: &[DVec2], dir: DVec2, [lo, hi]: Span) -> Option<Polygon> {
    let left = cut(poly, -dir, -lo);
    if left.len() < 3 {
        return None;
    }
    let out = cut(&left, dir, hi);
    if out.len() < 3 {
        return None;
    }
    let diameter = out
        .iter()
        .map(|p| p.distance_squared(out[0]))
        .fold(0., f64::max);
    (area(&out) > 1e-12 * diameter).then_some(out)
}

// A positive-X seam through the middle of the Y extent. A convex CCW
// polygon has one ascending crossing there. An artist can reassign seams.
fn seam(poly: &mut Polygon) {
    let [min, max] = bounds(poly, DVec2::Y);
    let mid = (min + max) * 0.5;
    for i in 0..poly.len() {
        let a = poly[i];
        let b = poly[(i + 1) % poly.len()];
        if a.y <= mid && b.y > mid {
            let t = (mid - a.y) / (b.y - a.y);
            if t < 1e-7 {
                poly.rotate_left(i);
            } else {
                if t < 1. - 1e-7 {
                    poly.insert(i + 1, a.lerp(b, t));
                }
                poly.rotate_left(i + 1);
            }
            break;
        }
    }
}

pub(super) fn widest_pair(strips: &[&Strip<'_>]) -> (Option<[usize; 2]>, f64) {
    let mut best = 0.;
    let mut pair = None;
    for (i, a) in strips.iter().enumerate() {
        for (j, b) in strips.iter().enumerate().skip(i + 1) {
            let d = (a.camera.yaw - b.camera.yaw).abs();
            let angle = d.min(180. - d);
            if angle > best {
                best = angle;
                pair = Some([i, j]);
            }
        }
    }
    (
        pair.filter(|&[i, j]| strips[i].dir.perp_dot(strips[j].dir).abs() >= MIN_AXIS_SINE),
        best,
    )
}

pub(super) fn intersect(
    strips: &[Strip<'_>],
    remaining: &mut usize,
) -> Result<(Option<Vec<Polygon>>, f64), String> {
    let full: Vec<_> = strips
        .iter()
        .filter(|s| s.row.coverage == RowCoverage::Full)
        .collect();
    let (pair, best) = widest_pair(&full);
    if strips.iter().any(|s| s.allowed.is_empty()) {
        return Ok((Some(Vec::new()), best));
    }
    let Some([i, j]) = pair else {
        return Ok((None, best));
    };
    let (a, b) = (full[i], full[j]);
    let extent = [a.allowed[0][0], a.allowed[a.allowed.len() - 1][1]];
    let mut polygons = restrict(seed(a, extent, b), strips, remaining)?;
    for poly in &mut polygons {
        seam(poly);
    }
    polygons.sort_by(|a, b| a[0].x.total_cmp(&b[0].x).then(a[0].y.total_cmp(&b[0].y)));
    Ok((Some(polygons), best))
}

/// The full hull can extend to infinity while a particular *required* foreground
/// run cannot. Test only its finite projection window against all other rows.
/// This temporary seed must never become an exported section.
pub(super) fn unbounded_gap(
    strip: &Strip<'_>,
    strips: &[Strip<'_>],
    remaining: &mut usize,
) -> Result<f64, String> {
    if strip.row.foreground_px.is_empty() {
        return Ok(0.);
    }
    let separation = |other: &Strip<'_>| strip.dir.perp_dot(other.dir).abs();
    let anchor = strips
        .iter()
        .filter(|other| {
            other.row.coverage == RowCoverage::Full && separation(other) >= MIN_AXIS_SINE
        })
        .max_by(|a, b| separation(a).total_cmp(&separation(b)));
    let Some(anchor) = anchor else {
        // A finite union of nonparallel cropped backgrounds can only exclude
        // bounded portions of each projection line. Check the parallel rows jointly.
        return strip.parallel_gap(strips, remaining);
    };
    let extent = strip
        .row
        .foreground_px
        .iter()
        .fold([f64::INFINITY, f64::NEG_INFINITY], |[lo, hi], &[a, b]| {
            [lo.min(a), hi.max(b)]
        })
        .map(|u| strip.camera.origin.x + u / strip.camera.scale);
    let cells = restrict(seed(strip, extent, anchor), strips, remaining)?;
    Ok(strip.unexplained(&cells))
}

fn restrict(
    initial: Polygon,
    strips: &[Strip<'_>],
    remaining: &mut usize,
) -> Result<Vec<Polygon>, String> {
    let mut polygons = vec![initial];
    for strip in strips {
        let mut next = Vec::new();
        for polygon in polygons {
            let cost = polygon.len() * strip.allowed.len();
            *remaining = remaining
                .checked_sub(cost)
                .ok_or("multiview clipping budget exceeded; split rows or simplify intervals")?;
            let [low, high] = bounds(&polygon, strip.dir);
            for &band in &strip.allowed {
                if band[0] >= high || band[1] <= low {
                    continue;
                }
                if let Some(cell) = intersect_band(&polygon, strip.dir, band) {
                    if next.len() >= 4096 {
                        return Err("more than 4096 disjoint cells; separate parts or add a constraining view first".into());
                    }
                    next.push(cell);
                }
            }
        }
        polygons = next;
        if polygons.is_empty() {
            break;
        }
    }
    Ok(polygons)
}
