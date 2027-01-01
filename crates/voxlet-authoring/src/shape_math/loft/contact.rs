//! Static contacts on the final triangles, excluding only the shared simplex
//! prescribed by the grid. Adjacent bands can intersect away from their seam.
use super::{Request, Warning};
use glam::DVec3;

#[derive(Clone, Copy)]
struct Bounds {
    lo: DVec3,
    hi: DVec3,
}

impl Bounds {
    fn triangle([a, b, c]: Triangle) -> Self {
        Self {
            lo: a.min(b).min(c),
            hi: a.max(b).max(c),
        }
    }

    fn union(self, other: Self) -> Self {
        Self {
            lo: self.lo.min(other.lo),
            hi: self.hi.max(other.hi),
        }
    }

    fn overlaps(self, other: Self) -> bool {
        self.lo.cmple(other.hi).all() && other.lo.cmple(self.hi).all()
    }
}

type Triangle = [DVec3; 3];

fn charge(remaining: &mut usize) -> Result<(), Warning> {
    *remaining = remaining
        .checked_sub(1)
        .ok_or(Warning::ContactBudgetExhausted)?;
    Ok(())
}

// With a shared vertex, a is the opposite segment [p,q,q]. Its in-plane
// separating normal comes from the other triangle, even in the coplanar case.
fn touches(
    a: Triangle,
    b: Triangle,
    segment: bool,
    remaining: &mut usize,
) -> Result<bool, Warning> {
    charge(remaining)?;
    if !Bounds::triangle(a).overlaps(Bounds::triangle(b)) {
        return Ok(false);
    }
    let origin = a[0];
    let a = a.map(|p| p - origin);
    let b = b.map(|p| p - origin);
    let span = a
        .iter()
        .chain(&b)
        .map(|p| p.abs().max_element())
        .fold(0., f64::max);
    let mut separates = |axis: DVec3| -> Result<bool, Warning> {
        charge(remaining)?;
        let project = |triangle: Triangle| {
            let dots = DVec3::from_array(triangle.map(|p| p.dot(axis)));
            (dots.min_element(), dots.max_element())
        };
        let (lo, hi) = project(a);
        let (other_lo, other_hi) = project(b);
        // Include touching boundaries. A zero axis cannot separate the pair.
        let epsilon = 64. * f64::EPSILON * span * axis.abs().max_element();
        Ok(hi + epsilon < other_lo || other_hi + epsilon < lo)
    };
    let edges = |[p, q, r]: Triangle| [q - p, r - q, p - r];
    let (e, f) = (edges(a), edges(b));
    let (u, v) = (e[0].cross(e[1]), f[0].cross(f[1]));
    if separates(v)? || (!segment && separates(u)?) {
        return Ok(false);
    }
    // Coplanar pairs also require in-plane normals to each boundary edge.
    for edge in f {
        if separates(v.cross(edge))? {
            return Ok(false);
        }
    }
    let normal = if segment { v } else { u };
    for edge in e.into_iter().take(if segment { 1 } else { 3 }) {
        if separates(normal.cross(edge))? {
            return Ok(false);
        }
        for other in f {
            if separates(edge.cross(other))? {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

fn extra_contact(
    mut a: [u32; 3],
    mut b: [u32; 3],
    points: &[DVec3],
    remaining: &mut usize,
) -> Result<bool, Warning> {
    // Align common indices first. Equal positions with distinct indices are
    // genuine contacts, including distinct columns meeting at the same tip.
    let mut shared = 0usize;
    for k in 0..3 {
        if let Some(j) = b[shared..].iter().position(|&id| id == a[k]) {
            a.swap(k, shared);
            b.swap(shared + j, shared);
            shared += 1;
        }
    }
    let a = a.map(|i| points[i as usize]);
    let b = b.map(|i| points[i as usize]);
    match shared {
        0 => touches(a, b, false, remaining),
        1 => {
            // Any additional intersection extends from the common vertex
            // until it meets at least one triangle's opposite edge.
            Ok(touches([a[1], a[2], a[2]], b, true, remaining)?
                || touches([b[1], b[2], b[2]], a, true, remaining)?)
        }
        2 => {
            // Off-plane faces intersect exactly along the shared edge.
            // Coplanar faces overlap only if both tips are on the same side.
            charge(remaining)?;
            let edge = a[1] - a[0];
            let p = a[2] - a[0];
            let q = b[2] - a[0];
            let normal = edge.cross(p);
            let eps = 64. * f64::EPSILON * edge.length() * p.length() * q.length();
            Ok(normal.dot(q).abs() <= eps && normal.dot(edge.cross(q)) > 0.)
        }
        _ => Ok(true),
    }
}

/// Grid::band emits two consecutive triangles per cell. Bounding contiguous
/// ranges keeps nearby columns together and gives a balanced tree even for
/// one long band. Index 1 is its root, indices n..2n are the n cells.
pub(super) fn inspect(
    input: &Request,
    points: &[DVec3],
    triangles: &[[u32; 3]],
) -> Result<(), Warning> {
    let columns = input.around;
    let n = triangles.len() / 2;
    let bands = n / columns;
    let bounds = |face: [u32; 3]| Bounds::triangle(face.map(|i| points[i as usize]));
    let mut tree = vec![bounds(triangles[0]); n];
    tree.extend(
        triangles
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| bounds(pair[0]).union(bounds(pair[1]))),
    );
    for i in (1..n).rev() {
        tree[i] = tree[2 * i].union(tree[2 * i + 1]);
    }

    let mut remaining = 8_000_000usize;
    let mut stack = vec![(1usize, 1usize)];
    while let Some((a, b)) = stack.pop() {
        charge(&mut remaining)?;
        if !tree[a].overlaps(tree[b]) {
            continue;
        }
        // Visit each unordered cell pair once. Also inspect the two faces
        // inside a cell, since a folded diagonal can overlap its own neighbor.
        if a == b && a < n {
            stack.extend([(2 * a, 2 * a), (2 * a + 1, 2 * a + 1), (2 * a, 2 * a + 1)]);
        } else if a < n && b < n {
            stack.extend([
                (2 * a, 2 * b),
                (2 * a + 1, 2 * b),
                (2 * a, 2 * b + 1),
                (2 * a + 1, 2 * b + 1),
            ]);
        } else if a < n {
            stack.extend([(2 * a, b), (2 * a + 1, b)]);
        } else if b < n {
            stack.extend([(a, 2 * b), (a, 2 * b + 1)]);
        } else {
            let (p, q) = (a - n, b - n);
            for x in [2 * p, 2 * p + 1] {
                for y in [2 * q, 2 * q + 1] {
                    if (p == q && x >= y)
                        || !extra_contact(triangles[x], triangles[y], points, &mut remaining)?
                    {
                        continue;
                    }
                    let (first_ring, second_ring) = (p / columns, q / columns);
                    let (first_column, second_column) = (p % columns, q % columns);
                    let gap = first_ring.abs_diff(second_ring);
                    return Err(if gap <= 1 || (input.closed && gap + 1 == bands) {
                        Warning::LocalContact {
                            first_ring,
                            first_column,
                            second_ring,
                            second_column,
                        }
                    } else {
                        Warning::NonlocalContact {
                            first_ring,
                            first_column,
                            second_ring,
                            second_column,
                        }
                    });
                }
            }
        }
    }
    Ok(())
}
