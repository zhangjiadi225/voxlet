//! Pixel-center coverage of the same oriented discs used by posed ray probes.
//! This is a geometry query, independent of shading, postprocessing and GPU budgets.
use super::{Frame, PartMap, Selection, Subject, VoxletLimits};
use glam::{Mat2, Vec2};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use voxlet_compiler::pipelines::surface::PointSelection;

/// Top-left viewport pixels. Rectangles are [x, y, width, height].
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Region {
    Point { at: [u32; 2] },
    Rect { rect: [u32; 4] },
    Mask { rect: [u32; 4], rows: Vec<String> },
}

struct Raster {
    rect: [u32; 4],
    cells: Vec<Cell>,
    remaining: usize,
}

struct Draw<'a> {
    actor: &'a str,
    part: &'a str,
    map: &'a PartMap,
}

impl Region {
    fn raster(&self, size: Vec2) -> Result<Raster, String> {
        let rect = match self {
            Self::Point { at: [x, y] } => [*x, *y, 1, 1],
            Self::Rect { rect } | Self::Mask { rect, .. } => *rect,
        };
        let [x, y, w, h] = rect;
        // Larger f32 coordinates can no longer represent half-pixel centers.
        if size.max_element() > (1 << 23) as f32
            || w == 0
            || h == 0
            || x.checked_add(w).is_none_or(|end| end > size.x as u32)
            || y.checked_add(h).is_none_or(|end| end > size.y as u32)
        {
            return Err("expected a nonempty region inside a pixel-addressable viewport".into());
        }
        let budget = VoxletLimits::default().max_uncompressed_bytes;
        let count = w as u64 * h as u64;
        if count > (budget / size_of::<Cell>()) as u64 {
            return Err("particle region exceeds raster budget".into());
        }
        let cells = if let Self::Mask { rows, .. } = self {
            if rows.len() != h as usize
                || rows.iter().any(|row| {
                    row.len() != w as usize || !row.bytes().all(|b| matches!(b, b'0' | b'1'))
                })
                || !rows.iter().any(|row| row.contains('1'))
            {
                return Err("expected a nonempty binary mask matching the region".into());
            }
            let mut cells = Vec::with_capacity(count as usize);
            cells.extend(rows.iter().flat_map(|row| row.bytes()).map(|b| {
                if b == b'1' {
                    Cell::Miss
                } else {
                    Cell::Skip
                }
            }));
            cells
        } else {
            vec![Cell::Miss; count as usize]
        };
        Ok(Raster {
            rect,
            cells,
            remaining: budget,
        })
    }
}

#[derive(Clone, Copy)]
enum Cell {
    Skip,
    Miss,
    Ambiguous(f32),
    Hit {
        depth: f32,
        radius_sq: f32,
        owner: (u32, u32), // draw, patch
        point: Option<u32>,
    },
}

impl Cell {
    fn offer(&mut self, depth: f32, radius_sq: f32, owner: (u32, u32), point: u32) {
        // On one coplanar patch prefer the disc closest to its center in
        // normalized tangent coordinates. Never resolve a tie by draw order.
        const EPS: f32 = 1e-6;
        let best = match *self {
            Self::Skip => return,
            Self::Miss => f32::INFINITY,
            Self::Ambiguous(z) | Self::Hit { depth: z, .. } => z,
        };
        if depth > best + EPS {
            return;
        }
        if depth < best - EPS {
            *self = Self::Hit {
                depth,
                radius_sq,
                owner,
                point: Some(point),
            };
            return;
        }
        if let Self::Hit {
            depth: z,
            radius_sq: r,
            owner: key,
            point: id,
        } = self
        {
            if *key == owner {
                *z = best.min(depth);
                if radius_sq < *r - EPS {
                    *r = radius_sq;
                    *id = Some(point);
                } else if (radius_sq - *r).abs() <= EPS {
                    *id = None;
                }
                return;
            }
        }
        *self = Self::Ambiguous(best.min(depth));
    }
}

impl Raster {
    fn project(
        &mut self,
        frame: &Frame<'_>,
        draw: u32,
        selection: &Selection<'_, '_>,
    ) -> Result<(), String> {
        let [x, y, w, h] = self.rect;
        let camera = &frame.observed.frame.camera;
        for d in selection.samples() {
            let facing = d.u.cross(d.v).normalize().dot(frame.forward);
            if facing.abs() < 1e-6 || (!selection.double_sided && facing > 0.) {
                continue;
            }
            let center = frame.screen(d.center);
            let u = frame.screen_vector(d.u);
            let v = frame.screen_vector(d.v);
            let radius = Vec2::new(u.x.hypot(v.x), u.y.hypot(v.y));
            if !center.is_finite() || !radius.is_finite() {
                return Err("nonfinite particle projection".into());
            }
            // Intersect this ellipse's bounding box with the region before
            // inverting the tangent basis or walking any pixels.
            let lo = (center - radius).floor().as_uvec2();
            let hi = (center + radius).ceil().as_uvec2();
            let (left, top) = (x.max(lo.x), y.max(lo.y));
            let (right, bottom) = ((x + w).min(hi.x), (y + h).min(hi.y));
            if left >= right || top >= bottom {
                continue;
            }
            // Bound worst-case overdraw even if thousands of huge discs coincide.
            self.remaining = self
                .remaining
                .checked_sub((right - left) as usize * (bottom - top) as usize)
                .ok_or("particle region exceeds projection budget")?;
            let basis = Mat2::from_cols(u, v);
            let determinant = basis.determinant();
            if determinant == 0. {
                continue;
            }
            if !determinant.is_finite() || !determinant.recip().is_finite() {
                return Err("unrepresentable particle projection".into());
            }
            let inverse = basis.inverse();
            let depth = (d.center - camera.target).dot(frame.forward);
            let dz = Vec2::new(d.u.dot(frame.forward), d.v.dot(frame.forward));
            let owner = (draw, selection.map.points[d.index as usize].patch);
            for py in top..bottom {
                for px in left..right {
                    let cell = &mut self.cells[((py - y) * w + (px - x)) as usize];
                    if matches!(cell, Cell::Skip) {
                        continue;
                    }
                    let offset = Vec2::new(px as f32 + 0.5, py as f32 + 0.5) - center;
                    let tangent = inverse * offset;
                    let r2 = tangent.length_squared();
                    if r2 <= 1. {
                        let z = depth + dz.dot(tangent);
                        if !z.is_finite() {
                            return Err("nonfinite particle depth".into());
                        }
                        cell.offer(z, r2, owner, d.index);
                    }
                }
            }
        }
        Ok(())
    }
}

#[derive(Default)]
struct Coverage {
    pixels: u32,
    runs: Vec<[u32; 3]>,
}

impl Coverage {
    fn add(&mut self, x: u32, y: u32, budget: &mut usize) -> Result<(), String> {
        self.pixels += 1;
        if let Some([row, _, end]) = self.runs.last_mut() {
            if *row == y && *end == x {
                *end += 1;
                return Ok(());
            }
        }
        charge(budget, size_of::<[Value; 4]>())?;
        self.runs.push([y, x, x + 1]);
        Ok(())
    }

    fn bounds(&self) -> [u32; 4] {
        let [top, mut left, mut right] = self.runs[0];
        for &[_, x0, x1] in &self.runs {
            left = left.min(x0);
            right = right.max(x1);
        }
        [
            left,
            top,
            right - left,
            self.runs.last().unwrap()[0] - top + 1,
        ]
    }
}

fn charge(budget: &mut usize, bytes: usize) -> Result<(), String> {
    *budget = budget
        .checked_sub(bytes)
        .ok_or("particle region exceeds output budget")?;
    Ok(())
}

#[derive(Default)]
struct Group {
    coverage: Coverage,
    points: BTreeSet<u32>,
}

impl Group {
    fn report(
        self,
        draw: &Draw<'_>,
        patch: u32,
        (revision, rep): (&str, &str),
        details: bool,
        budget: &mut usize,
    ) -> Result<Value, String> {
        let Draw { actor, part, map } = *draw;
        let patch = &map.patches[patch as usize];
        let count = self.points.len();
        // Include the repeated strings and nested selection in the output budget.
        charge(
            budget,
            actor.len() + 2 * (revision.len() + rep.len() + part.len() + patch.len()),
        )?;
        let mut report = json!({
            "actor":actor, "part":part, "patch":patch, "revision":revision, "rep":rep,
            "count":count, "bounds":self.coverage.bounds(),
            "pixels":self.coverage.pixels, "runs": self.coverage.runs,
        });
        let mut ids = BTreeSet::new();
        let mut samples = Vec::new();
        if let Some(names) = map.point_ids.get(patch) {
            for point in self.points {
                let id = map
                    .point_id(&map.points[point as usize])
                    .ok_or("missing particle point ID")?;
                if details {
                    charge(budget, size_of::<Value>() + id.len())?;
                }
                ids.insert(id);
            }
            if ids.len() != count {
                return Err("ambiguous source point IDs".into());
            }
            let selection = PointSelection::from_names(revision, rep, part, patch, names, &ids)?;
            for [first, last] in &selection.ranges {
                charge(budget, size_of::<[Value; 3]>() + first.len() + last.len())?;
            }
            report["selection"] = json!(selection);
        } else if details {
            for point in self.points {
                charge(budget, size_of::<[Value; 8]>())?;
                let address = &map.points[point as usize];
                samples.push(json!({"section": address.section, "uv": address.uv}));
            }
        }
        if details {
            report["ids"] = json!(ids);
            report["samples"] = Value::Array(samples);
        }
        Ok(report)
    }
}

impl Frame<'_> {
    pub(crate) fn probe_region<'a>(
        &self,
        region: &Region,
        subject: Option<&Subject>,
        details: bool,
        source: impl Fn(&str) -> Result<(&'a str, &'a str), String>,
    ) -> Result<Value, String> {
        let frame = &self.observed.frame;
        if subject.is_none()
            && (!frame.card_instances.is_empty() || !frame.brick_instances.is_empty())
        {
            return Err(
                "mixed scenes require an explicit particle subject; other geometry is excluded"
                    .into(),
            );
        }
        let mut raster = region.raster(self.size)?;
        let mut draws = Vec::new();
        let mut result = Ok(());
        self.selections(subject, |s| {
            if result.is_ok() {
                result = raster.project(self, draws.len() as u32, &s);
                draws.push(Draw {
                    actor: s.actor,
                    part: s.part,
                    map: s.map,
                });
            }
        })?;
        result?;

        let [x, y, w, _] = raster.rect;
        let mut groups = BTreeMap::<_, Group>::new();
        let mut missed = Coverage::default();
        let mut ambiguous = Coverage::default();
        let mut hit_pixels = 0;
        let mut budget = VoxletLimits::default().max_uncompressed_bytes;
        for (i, cell) in raster.cells.into_iter().enumerate() {
            let coverage = match cell {
                Cell::Skip => continue,
                Cell::Miss => &mut missed,
                Cell::Ambiguous(_) | Cell::Hit { point: None, .. } => &mut ambiguous,
                Cell::Hit {
                    owner,
                    point: Some(point),
                    ..
                } => {
                    let group = groups.entry(owner).or_default();
                    if group.coverage.pixels == 0 {
                        charge(&mut budget, size_of::<[Value; 32]>())?;
                    }
                    if group.points.insert(point) {
                        // The unique index set is retained even for compact output.
                        charge(&mut budget, size_of::<Value>())?;
                    }
                    hit_pixels += 1;
                    &mut group.coverage
                }
            };
            coverage.add(x + i as u32 % w, y + i as u32 / w, &mut budget)?;
        }
        let mut report = json!({
            "method":"projected_particle_discs", "detail":self.detail, "final_color":"not_measured",
            "size": self.size.as_uvec2().to_array(), "rect":raster.rect, "subject":subject,
            "selected_pixels": hit_pixels + missed.pixels + ambiguous.pixels,
            "hit_pixels":hit_pixels, "missed_pixels":missed.pixels, "ambiguous_pixels":ambiguous.pixels,
            "missed_runs":missed.runs, "ambiguous_runs":ambiguous.runs,
        });
        let mut hits = Vec::with_capacity(groups.len());
        for ((draw, patch), group) in groups {
            let draw = &draws[draw as usize];
            hits.push(group.report(draw, patch, source(draw.actor)?, details, &mut budget)?);
        }
        report["groups"] = Value::Array(hits);
        Ok(report)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use voxlet_compiler::pipelines::surface::Address;

    #[test]
    fn cropped_binary_mask_validates_before_rasterizing() {
        let size = Vec2::splat(8.);
        let mask = |row: &str| Region::Mask {
            rect: [6, 7, 2, 1],
            rows: vec![row.into()],
        };
        let raster = mask("01").raster(size).unwrap();
        assert!(matches!(raster.cells.as_slice(), [Cell::Skip, Cell::Miss]));
        for invalid in ["00", "01x", "0", "1x", "é"] {
            assert!(mask(invalid).raster(size).is_err());
        }
        assert!(Region::Point { at: [u32::MAX, 0] }.raster(size).is_err());
        assert!(Region::Rect { rect: [1, 0, 8, 8] }.raster(size).is_err());
        assert!(Region::Rect {
            rect: [0, 0, 65536, 65536]
        }
        .raster(Vec2::splat(65536.))
        .is_err());
    }

    #[test]
    fn occlusion_and_coplanar_ties_do_not_pick_the_first_draw() {
        let mut cell = Cell::Miss;
        cell.offer(0., 0.5, (0, 0), 1);
        cell.offer(0., 0.5, (0, 0), 2);
        assert!(matches!(cell, Cell::Hit { point: None, .. }));
        cell.offer(0., 0.1, (0, 0), 3);
        assert!(matches!(cell, Cell::Hit { point: Some(3), .. }));
        cell.offer(0., 0., (0, 1), 4);
        cell.offer(1., 0., (0, 0), 5);
        assert!(matches!(cell, Cell::Ambiguous(_)));
        cell.offer(-1., 0.9, (1, 0), 6);
        cell.offer(0., 0., (0, 0), 7);
        assert!(matches!(cell, Cell::Hit { point: Some(6), .. }));
    }

    #[test]
    fn only_named_points_resolve_to_source_selections() {
        let map = PartMap {
            surfel_id: None,
            patches: vec!["raw".into(), "generated".into()],
            points: vec![
                Address {
                    patch: 0,
                    section: 2,
                    uv: [0.; 2],
                },
                Address {
                    patch: 0,
                    section: 0,
                    uv: [0.; 2],
                },
                Address {
                    patch: 1,
                    section: 9,
                    uv: [0.25, 0.5],
                },
            ],
            point_ids: BTreeMap::from([("raw".into(), vec!["a".into(), "b".into(), "c".into()])]),
            anchors: BTreeMap::new(),
            rest_origin: [0.; 3],
        };
        let draw = Draw {
            actor: "a",
            part: "p",
            map: &map,
        };
        let report = |patch, points, details| {
            let mut budget = 16384;
            let mut coverage = Coverage::default();
            for (x, y) in [(1, 2), (2, 2), (4, 2), (1, 4)] {
                coverage.add(x, y, &mut budget).unwrap();
            }
            Group { coverage, points }
                .report(&draw, patch, ("revision", "rep"), details, &mut budget)
                .unwrap()
        };
        let raw = report(0, BTreeSet::from([0, 1]), false);
        assert_eq!(raw["runs"], json!([[2, 1, 3], [2, 4, 5], [4, 1, 2]]));
        assert_eq!(raw["bounds"], json!([1, 2, 4, 3]));
        assert_eq!(raw["selection"]["ranges"], json!([["a", "a"], ["c", "c"]]));
        assert!(raw.get("ids").is_none());
        let generated = report(1, BTreeSet::from([2]), true);
        assert!(generated.get("selection").is_none());
        assert_eq!(generated["samples"], json!([{"section":9,"uv":[0.25,0.5]}]));
    }
}
