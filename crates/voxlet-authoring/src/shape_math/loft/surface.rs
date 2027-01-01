use super::{contact, path::Path, profile, Frame, Output, Request, Warning};
use glam::{DVec2, DVec3};

// The compiler uses this radius relative to the local plane sampling interval.
const COVERAGE: f64 = 0.79;

// Construct the final mesh from coordinates rounded to the actual output precision.
// An edge that collapses during f64 -> f32 conversion must not receive a fictitious normal.
pub(super) fn build(
    input: &Request,
    topology_id: &str,
    profiles: &[profile::StationRing],
    path: &Path,
) -> Result<Output, String> {
    let n = input.around;
    let rows = path.rings.len();
    let count = n * rows;
    let mut points = Vec::with_capacity(count);
    let mut frames = Vec::with_capacity(rows);
    let mut ring = Vec::with_capacity(n);
    for (i, sample) in path.rings.iter().enumerate() {
        let edge = sample.edge;
        let offset = DVec2::new(
            edge.interpolate(|s| profiles[s].offset.x),
            edge.interpolate(|s| profiles[s].offset.y),
        );
        ring.clear();
        for j in 0..n {
            let p = offset
                + DVec2::new(
                    edge.interpolate(|s| profiles[s].points[j].x),
                    edge.interpolate(|s| profiles[s].points[j].y),
                );
            let world = (sample.center + p.x * sample.u + p.y * sample.v).as_vec3();
            if !world.is_finite() {
                return Err(format!("loft ring {i} column {j} exceeds coordinate range"));
            }
            let world = world.as_dvec3();
            points.push(world);
            // Report the cross-section actually carried by the f32 source,
            // including any distortion at large offsets from the origin.
            let local = world - sample.center;
            ring.push(DVec2::new(local.dot(sample.u), local.dot(sample.v)));
        }
        let (area, perimeter) =
            profile::measure(&ring).map_err(|e| format!("loft ring {i}: {e}"))?;
        frames.push(Frame {
            segment: edge.start,
            fraction: edge.fraction,
            distance: sample.distance,
            center: sample.center.to_array(),
            tangent: sample.tangent.to_array(),
            u_axis: sample.u.to_array(),
            v_axis: sample.v.to_array(),
            area,
            perimeter,
            resample_max_error: edge.station().and_then(|s| profiles[s].resample_max_error),
        });
    }

    let mut mesh = Grid {
        points,
        sums: vec![DVec3::ZERO; count],
        radii: vec![0.0; count],
        triangles: Vec::with_capacity(2 * count),
        warnings: Vec::new(),
    };
    // No caps on an open spine. Independent inner and outer walls keep distinct IDs.
    for i in 0..rows - usize::from(!input.closed) {
        mesh.band(input, path, i)?;
    }
    mesh.spacing(input);
    if let Err(warning) = contact::inspect(input, &mesh.points, &mesh.triangles) {
        mesh.warnings.push(warning);
    }
    let mut ids = Vec::with_capacity(count);
    let mut normals = Vec::with_capacity(count);
    for (k, sum) in mesh.sums.iter().enumerate() {
        let normal = sum.try_normalize().ok_or_else(|| {
            format!("loft vertex {k} has no consistent normal; inspect the bend and twist")
        })?;
        normals.push(normal.as_vec3().to_array());
        ids.push(format!("l{topology_id}.{:05}.{:03}", k / n, k % n));
    }
    Ok(Output {
        topology_id: topology_id.to_owned(),
        ids,
        positions: mesh
            .points
            .into_iter()
            .map(|p| p.as_vec3().to_array())
            .collect(),
        normals,
        triangles: mesh.triangles,
        radii: mesh.radii,
        warnings: mesh.warnings,
        length: path.length,
        closure_correction_deg: path.correction.to_degrees(),
        frames,
    })
}

struct Grid {
    points: Vec<DVec3>,
    sums: Vec<DVec3>,
    triangles: Vec<[u32; 3]>,
    radii: Vec<f32>,
    warnings: Vec<Warning>,
}

impl Grid {
    fn band(&mut self, input: &Request, path: &Path, i: usize) -> Result<(), String> {
        let next = (i + 1) % path.rings.len();
        let a = &path.rings[i];
        let b = &path.rings[next];
        let chord = b.center - a.center;
        let end_distance = if next == 0 { path.length } else { b.distance };
        let step_deg = b.roll - a.roll
            + path.correction.to_degrees() * ((end_distance - a.distance) / path.length);
        if step_deg.abs() >= 180.0 {
            return Err(format!(
                "loft ring {i} has an ambiguous twist step of {step_deg} degrees; increase steps"
            ));
        }
        if step_deg.abs() >= 90.0 {
            self.warnings
                .push(Warning::SparseTwist { ring: i, step_deg });
        }

        let n = input.around;
        let mut max_radius: f64 = 0.;
        let mut min_advance = f64::INFINITY;
        let mut column = 0;
        let mut worst_cell = (0, 1.);
        for j in 0..n {
            let k = (j + 1) % n;
            let (p, q) = (i * n + j, i * n + k);
            let (r, s) = (next * n + j, next * n + k);
            let delta = self.points[r] - self.points[p];
            // Tangent denominators are positive by the frame transport check.
            let advance = (delta.dot(a.tangent) / chord.dot(a.tangent))
                .min(delta.dot(b.tangent) / chord.dot(b.tangent));
            if advance <= min_advance {
                min_advance = advance;
                column = j;
            }
            max_radius = max_radius
                .max(self.points[p].distance(a.center))
                .max(self.points[r].distance(b.center));

            // A half-turn mistake in the correspondence of two *valid* contours
            // can fold every connecting quad even if the spine is straight.
            let first = self.triangle([p, q, r], input.inward)?;
            let second = self.triangle([q, s, r], input.inward)?;
            let cosine = first.dot(second) / (first.length() * second.length());
            if cosine < worst_cell.1 {
                worst_cell = (j, cosine.clamp(-1.0, 1.0));
            }
            self.cover(p, r)?;
            self.cover(p, q)?;
            if !input.closed && next == path.rings.len() - 1 {
                self.cover(r, s)?;
            }
        }
        let radius_over_bend = max_radius * a.tangent.distance(b.tangent) / chord.length();
        if radius_over_bend >= 1.0 {
            self.warnings.push(Warning::CurvatureRisk {
                ring: i,
                radius_over_bend,
            });
        }
        if min_advance <= 0. {
            self.warnings.push(Warning::FoldRisk {
                ring: i,
                column,
                min_advance,
            });
        }
        if worst_cell.1 <= 0. {
            self.warnings.push(Warning::TwistedCell {
                ring: i,
                column: worst_cell.0,
                normal_cosine: worst_cell.1,
            });
        }
        Ok(())
    }

    /// A vertex is covered by the largest incident grid edge. Check that
    /// radius against all four neighbors, including the preceding band.
    fn spacing(&mut self, input: &Request) {
        let n = input.around;
        let rows = self.points.len() / n;
        for i in 0..rows {
            let mut worst = [0.; 2];
            let mut warnings = [None, None];
            for j in 0..n {
                let p = i * n + j;
                let previous = (i > 0 || input.closed).then_some(((i + rows - 1) % rows) * n + j);
                let next = (i + 1 < rows || input.closed).then_some(((i + 1) % rows) * n + j);
                let incident = [
                    Some(i * n + (j + n - 1) % n),
                    Some(i * n + (j + 1) % n),
                    previous,
                    next,
                ]
                .map(|q| q.map(|q| self.points[p].distance(self.points[q])));
                for (a, &first) in incident.iter().enumerate() {
                    let Some(x) = first else { continue };
                    for (b, &second) in incident.iter().enumerate().skip(a + 1) {
                        let Some(y) = second else { continue };
                        // Compare the same rounded radius used by cover().
                        let ratio = f64::from((COVERAGE * x.max(y)) as f32) / x.min(y);
                        let parallel = (a / 2) == (b / 2);
                        let index = usize::from(parallel);
                        if ratio < 2. || ratio <= worst[index] {
                            continue;
                        }
                        worst[index] = ratio;
                        warnings[index] = Some(if parallel {
                            Warning::AbruptSpacing {
                                ring: i,
                                column: j,
                                direction: if a < 2 { "across" } else { "along" },
                                shortest: x.min(y),
                                longest: x.max(y),
                            }
                        } else {
                            Warning::UnevenSpacing {
                                ring: i,
                                column: j,
                                along: y,
                                across: x,
                            }
                        });
                    }
                }
            }
            self.warnings.extend(warnings.into_iter().flatten());
        }
    }

    fn triangle(&mut self, mut face: [usize; 3], inward: bool) -> Result<DVec3, String> {
        if inward {
            face.swap(1, 2);
        }
        let [a, b, c] = face;
        let ab = self.points[b] - self.points[a];
        let ac = self.points[c] - self.points[a];
        let area = ab.cross(ac);
        if area.length_squared() <= 1e-24 * ab.length_squared() * ac.length_squared() {
            return Err(format!(
                "loft triangle {face:?} is degenerate; check scale, seams and station spacing"
            ));
        }
        for index in face {
            self.sums[index] += area;
        }
        self.triangles.push(face.map(|k| k as u32));
        Ok(area)
    }

    fn cover(&mut self, a: usize, b: usize) -> Result<(), String> {
        // Match the compiler's plane heuristic on local grid edges, not quad diagonals.
        let length = self.points[a].distance(self.points[b]);
        let radius = (COVERAGE * length) as f32;
        if !radius.is_finite() || radius <= 0. {
            return Err(format!(
                "loft edge {a}-{b} has invalid coverage; rescale the source"
            ));
        }
        self.radii[a] = self.radii[a].max(radius);
        self.radii[b] = self.radii[b].max(radius);
        Ok(())
    }
}
