//! Integrate both poses over the same unit pixel. Bound memory by sweeping
//! rows and columns instead of storing the clipped fragments of a whole row.
use super::{
    charge,
    footprint::{Integral, Texture},
    geometry, point, Domain, Image, Ink, Output, Request,
};
use glam::DVec2;
use std::mem::size_of;

type Triangle = [DVec2; 3];

#[derive(Default)]
pub(super) struct Coverage {
    pub source: f64,
    pub target: f64,
    pub contained: bool,
    pub from: Option<DVec2>,
    pub filtered: Option<Ink>,
}

pub(super) fn face_counts(
    input: &Request,
    result: &Output,
    shifts: &[Option<DVec2>],
) -> Vec<usize> {
    let mut counts = vec![0; shifts.len()];
    for t in &input.triangles {
        let label = result.components[t[0]] + 1;
        if shifts[label].is_none() {
            counts[label] += 2; // source and target
        }
    }
    counts
}

pub(super) fn scratch_bytes(counts: &[usize]) -> usize {
    // Both poses are grouped exactly once. Only the current component needs
    // the row and column active sets, even when many thin faces share a cell.
    counts.len() * (size_of::<usize>() + size_of::<Vec<Face>>())
        + counts.iter().sum::<usize>() * size_of::<Face>()
        + counts.iter().copied().max().unwrap_or(0) * 2 * size_of::<&Face>()
}

struct Piece {
    polygon: [DVec2; 10],
    count: usize,
    area: f64,
    centroid_offset: DVec2,
}

/// Clip a pixel to either a single triangle or a source-target pair.
/// Each of the six half-planes can add at most one vertex to the square.
/// Use local coordinates to avoid cancellation at large canvas offsets.
fn fragment(
    triangles: &[Triangle],
    center: DVec2,
    budget: &mut usize,
) -> Result<Option<Piece>, String> {
    let mut polygon = [DVec2::ZERO; 10];
    polygon[..4].copy_from_slice(&[
        DVec2::new(-0.5, -0.5),
        DVec2::new(0.5, -0.5),
        DVec2::new(0.5, 0.5),
        DVec2::new(-0.5, 0.5),
    ]);
    let mut count = 4;
    let mut partial = false;
    for tri in triangles {
        let [a, b, c] = tri.map(|p| p - center);
        let sign = (b - a).perp_dot(c - a).signum();
        for (p, q) in [(a, b), (b, c), (c, a)] {
            let edge = q - p;
            let distance = |v: DVec2| sign * edge.perp_dot(v - p);
            let d = distance(DVec2::ZERO);
            let reach = (edge.x.abs() + edge.y.abs()) * 0.5;
            if d <= -reach {
                return Ok(None);
            }
            if d >= reach {
                continue;
            }
            partial = true;
            charge(budget, count)?;
            let mut clipped = [DVec2::ZERO; 10];
            let mut len = 0;
            let mut push = |p| -> Result<(), String> {
                // Fail closed if repeated near-coincident cuts lose convexity
                // to roundoff and exceed the exact geometric vertex bound.
                *clipped
                    .get_mut(len)
                    .ok_or("warp unstable pixel intersection")? = p;
                len += 1;
                Ok(())
            };
            let mut prev = polygon[count - 1];
            let mut left = distance(prev);
            for &curr in &polygon[..count] {
                let right = distance(curr);
                if left * right < 0. {
                    push(prev + (curr - prev) * (left / (left - right)))?;
                }
                if right >= 0. {
                    push(curr)?;
                }
                prev = curr;
                left = right;
            }
            if len < 3 {
                return Ok(None);
            }
            polygon = clipped;
            count = len;
        }
    }
    if !partial {
        return Ok(Some(Piece {
            polygon,
            count,
            area: 1.,
            centroid_offset: DVec2::ZERO,
        }));
    }
    let base = polygon[0];
    let mut twice_area = 0.;
    let mut moment = DVec2::ZERO;
    for pair in polygon[1..count].windows(2) {
        let area = (pair[0] - base).perp_dot(pair[1] - base);
        twice_area += area;
        moment += area * (base + pair[0] + pair[1]);
    }
    let area = twice_area * 0.5;
    Ok((area > 0.).then(|| Piece {
        polygon,
        count,
        area,
        centroid_offset: moment / (3. * twice_area),
    }))
}

struct Face {
    id: usize,
    source: bool,
    minified: bool,
    triangle: Triangle,
    lo: [u32; 2],
    hi: [u32; 2],
}

// Keep this relative to target area. A small, disjoint sliver should never
// pass merely because its area is less than an absolute pixel tolerance.
const RELATIVE_AREA_EPSILON: f64 = 1e-10;

fn intersection_area(
    pixel: &Coverage,
    faces: &[&Face],
    center: DVec2,
    selected: bool,
    budget: &mut usize,
) -> Result<f64, String> {
    if pixel.target == 0. || pixel.source == 1. {
        return Ok(pixel.target);
    }
    let required = pixel.target * (1. - RELATIVE_AREA_EPSILON);
    if pixel.source == 0. || (selected && pixel.source < required) {
        // Owned texels need just the containment decision. Other texels
        // need the new area, even when the two coverages are very different.
        return Ok(0.);
    }
    // Each pose was checked for self-overlap. Pairwise intersections are
    // therefore disjoint up to edges, even when the triangulation moves.
    // Equal coverage alone could put the target on the opposite side.
    let mut common = 0.;
    for dst in faces.iter().filter(|f| !f.source) {
        charge(budget, faces.len())?;
        for src in faces.iter().filter(|f| f.source) {
            if let Some(Piece { area, .. }) =
                fragment(&[dst.triangle, src.triangle], center, budget)?
            {
                common += area;
            }
        }
    }
    Ok(common.min(pixel.target))
}

/// The clipped fragment is known to lie inside this face. Clamp tiny
/// barycentric excursions when a thin fragment's centroid rounds to an edge.
fn source_at(source: Triangle, [a, b, c]: Triangle, at: DVec2) -> DVec2 {
    let det = (b - a).perp_dot(c - a);
    let w = [
        (b - at).perp_dot(c - at),
        (c - at).perp_dot(a - at),
        (a - at).perp_dot(b - at),
    ]
    .map(|v| (v / det).clamp(0., 1.));
    let total = w.iter().sum::<f64>();
    geometry::interpolate(source, w.map(|x| x / total))
}

/// Return the contribution and destination area of this particular face.
/// Only unowned cells with previous coverage pass old faces for subtraction.
fn filtered_piece(
    texture: &Texture<'_>,
    source: Triangle,
    face: &Face,
    piece: &Piece,
    old: &[&Face],
    center: DVec2,
    budget: &mut usize,
) -> Result<(Ink, f64), String> {
    let mut covered = Integral::default();
    let mut area = piece.area;
    let mut moment = piece.centroid_offset * area;
    charge(budget, old.len())?;
    for previous in old.iter().filter(|f| f.source) {
        let Some(common) = fragment(&[face.triangle, previous.triangle], center, budget)? else {
            continue;
        };
        area -= common.area;
        moment -= common.centroid_offset * common.area;
        if area <= piece.area * RELATIVE_AREA_EPSILON {
            return Ok((Ink::default(), 0.));
        }
        if face.minified {
            covered.accumulate(texture.integrate(
                source,
                face.triangle,
                center,
                &common.polygon[..common.count],
                budget,
            )?);
        }
    }
    if face.minified {
        let full = texture.integrate(
            source,
            face.triangle,
            center,
            &piece.polygon[..piece.count],
            budget,
        )?;
        if let Some(ink) = full.uncovered(covered, area) {
            return Ok((ink, area));
        }
    }
    // A fractional border can miss all owned texel centers. For that case
    // and adjacent regular faces, use the centroid of the remaining area.
    let at = source_at(source, face.triangle, center + moment / area);
    let ink = texture
        .image
        .linear(texture.domain, texture.label, at, Some(area));
    Ok((ink, area))
}

fn integrate(
    input: &Request,
    texture: &Texture<'_>,
    faces: &[&Face],
    center: DVec2,
    budget: &mut usize,
) -> Result<Coverage, String> {
    let mut pixel = Coverage::default();
    let domain = texture.domain;
    let selected =
        domain.labels[domain.bounds.index(center.x as u32, center.y as u32)] == texture.label;
    for face in faces.iter().filter(|f| f.source) {
        if let Some(piece) = fragment(&[face.triangle], center, budget)? {
            pixel.source += piece.area;
        }
    }
    pixel.source = pixel.source.min(1.);
    let old = if !selected && pixel.source > 0. {
        faces
    } else {
        &[]
    };
    let mut filtered_area = 0.;
    let mut priority = 0.;
    let mut winner = usize::MAX;
    // Decide from real fragments. An empty corner of a minified triangle's
    // bounding box must not change how the adjacent full-size faces sample.
    let first = faces.iter().filter(|f| f.minified);
    let rest = faces.iter().filter(|f| !f.source && !f.minified);
    for face in first.chain(rest) {
        let Some(piece) = fragment(&[face.triangle], center, budget)? else {
            continue;
        };
        let area = piece.area;
        pixel.target += area;
        if face.minified || pixel.filtered.is_some() {
            // A single destination pixel may collect several source faces.
            // Accumulate in premultiplied linear light before quantization.
            let source = input.triangles[face.id].map(|i| point(input.positions[i]));
            let (ink, contribution) =
                filtered_piece(texture, source, face, &piece, old, center, budget)?;
            filtered_area += contribution;
            pixel.filtered.get_or_insert_with(Ink::default).combine(ink);
            continue;
        }
        // One texture lookup. Prefer the center owner, then the largest
        // fragment, breaking ties in input order on both sweeps.
        let weights = geometry::weights(face.triangle, center);
        let rank = if weights.is_some() { 2. } else { area };
        if rank > priority || (rank == priority && face.id < winner) {
            priority = rank;
            winner = face.id;
            let source = input.triangles[winner].map(|i| point(input.positions[i]));
            pixel.from = Some(weights.map_or_else(
                || source_at(source, face.triangle, center + piece.centroid_offset),
                |w| geometry::interpolate(source, w),
            ));
        }
    }
    pixel.target = pixel.target.min(1.);
    if !selected && pixel.filtered.is_some() {
        // This area already excludes old coverage, face by face. Scaling
        // the full-pixel mean by the area difference would mix old colors.
        pixel.contained = filtered_area <= pixel.target * RELATIVE_AREA_EPSILON;
        pixel.target = if pixel.contained {
            0.
        } else {
            filtered_area.min(1.)
        };
        return Ok(pixel);
    }
    let common = intersection_area(&pixel, faces, center, selected, budget)?;
    pixel.contained = common >= pixel.target * (1. - RELATIVE_AREA_EPSILON);
    if pixel.contained
        && (pixel.source - pixel.target).abs() <= pixel.target * RELATIVE_AREA_EPSILON
    {
        // Make the two weights exactly complementary along a stationary seam.
        pixel.target = pixel.source;
    }
    if !selected {
        // Only newly occupied area is attributable to this component.
        // Infinitesimal outward motion must not activate the entire sliver.
        pixel.target = if pixel.contained {
            0.
        } else {
            pixel.target - common
        };
    }
    if let Some(ink) = &mut pixel.filtered {
        ink.scale(pixel.target / filtered_area);
    }
    Ok(pixel)
}

pub(super) fn visit(
    input: &Request,
    result: &Output,
    image: &Image,
    domain: &Domain,
    counts: &[usize],
    budget: &mut usize,
    mut emit: impl FnMut(u16, u32, u32, Coverage) -> Result<(), String>,
) -> Result<(), String> {
    let mut groups: Vec<Vec<Face>> = counts.iter().copied().map(Vec::with_capacity).collect();
    for (id, &t) in input.triangles.iter().enumerate() {
        let label = result.components[t[0]] + 1;
        if counts[label] == 0 {
            continue;
        }
        for (source, points) in [(true, &input.positions), (false, &result.positions)] {
            let triangle = t.map(|i| point(points[i]));
            let [a, b, c] = triangle;
            let lo = a.min(b).min(c).floor().to_array().map(|p| p as u32);
            let hi = a.max(b).max(c).ceil().to_array().map(|p| p as u32);
            charge(budget, (hi[0] - lo[0]) as usize * (hi[1] - lo[1]) as usize)?;
            groups[label].push(Face {
                id,
                source,
                minified: !source && result.deformation[id].stretch[0] < 0.5,
                triangle,
                lo,
                hi,
            });
        }
    }
    for (label, mut faces) in groups.into_iter().enumerate() {
        if faces.is_empty() {
            continue;
        }
        charge(budget, faces.len() * faces.len().ilog2() as usize)?;
        faces.sort_unstable_by_key(|f| (f.lo[1], f.id, f.source));
        let mut row = Vec::<&Face>::with_capacity(faces.len());
        let mut active = Vec::<&Face>::with_capacity(faces.len());
        let mut next = 0;
        let mut y = faces[0].lo[1];
        while next < faces.len() || !row.is_empty() {
            if row.is_empty() {
                y = faces[next].lo[1];
            }
            if next < faces.len() && faces[next].lo[1] == y {
                while next < faces.len() && faces[next].lo[1] == y {
                    row.push(&faces[next]);
                    next += 1;
                }
                // Removing expired faces preserves this order between events.
                charge(budget, row.len() * row.len().ilog2() as usize)?;
                row.sort_unstable_by_key(|f| (f.lo[0], f.id, f.source));
            }
            let mut first = 0;
            let mut x = row[0].lo[0];
            while first < row.len() || !active.is_empty() {
                if active.is_empty() {
                    x = row[first].lo[0];
                }
                while first < row.len() && row[first].lo[0] == x {
                    active.push(row[first]);
                    first += 1;
                }
                let center = DVec2::new(x as f64 + 0.5, y as f64 + 0.5);
                let pixel = integrate(
                    input,
                    &Texture {
                        image,
                        domain,
                        label: label as u16,
                    },
                    &active,
                    center,
                    budget,
                )?;
                if pixel.source > 0. || pixel.target > 0. {
                    emit(label as u16, x, y, pixel)?;
                }
                x += 1;
                active.retain(|f| f.hi[0] > x);
            }
            y += 1;
            row.retain(|f| f.hi[1] > y);
        }
    }
    Ok(())
}
