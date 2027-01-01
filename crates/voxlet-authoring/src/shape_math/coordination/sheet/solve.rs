use super::{
    warp, BoundPiece, BoundSeam, Diagnostics, Document, DrawingScope, FollowReport,
    LayerProjection, PieceReport, Prepared, Projection, Proposal, Residual, StageReport, Transform,
    Triangle,
};
use glam::{DMat2, DVec2, Vec2};
use std::collections::BTreeMap;

impl StageReport {
    pub(super) fn collect(result: &mut warp::Output, sizes: &[usize]) -> Result<Self, String> {
        let (triangle, face) = result
            .deformation
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| {
                a.minimum_linear_area_ratio
                    .total_cmp(&b.minimum_linear_area_ratio)
            })
            .ok_or("sheet warp returned no triangle measurements")?;
        // Auto can switch from a global similarity to a rigid reference plus
        // a harmonic correction, even under a subpixel change of one handle.
        if result.component_fits.len() != sizes.len() {
            return Err("inconsistent warp component count".into());
        }
        let mut component_alignments = Vec::with_capacity(sizes.len());
        let mut free_branch = String::with_capacity(sizes.len());
        for (fit, &vertices) in result.component_fits.iter().zip(sizes) {
            component_alignments.push(fit.alignment);
            if vertices > fit.handles {
                free_branch.push(match fit.alignment {
                    warp::Alignment::Rigid => 'r',
                    warp::Alignment::Similarity => 's',
                    warp::Alignment::Affine => 'a',
                    warp::Alignment::Auto => return Err("unresolved warp alignment".into()),
                });
            }
        }
        Ok(Self {
            worst_linear_triangle: Triangle {
                triangle,
                area_ratio: face.minimum_linear_area_ratio,
                t: face.minimum_at,
                final_area_ratio: face.area_ratio,
                final_stretch: face.stretch,
            },
            linear_contact: result.linear_contact.take(),
            component_alignments,
            free_branch,
        })
    }
}

impl Transform {
    fn apply(&self, values: &[f32], positions: &mut [DVec2]) -> Result<(), String> {
        let scale: f64 = self.factors.iter().map(|&i| f64::from(values[i])).product();
        let degrees = self.rotate_deg * scale;
        let shift = self.translate * scale;
        if !degrees.is_finite() || !shift.is_finite() {
            return Err("nonfinite control product".into());
        }
        let (s, c) = degrees.to_radians().sin_cos();
        let rotation = DMat2::from_cols(DVec2::new(c, s), DVec2::new(-s, c));
        for &v in &self.vertices {
            let p = &mut positions[v];
            if degrees != 0. {
                *p = self.pivot + rotation * (*p - self.pivot);
            }
            *p += shift;
            if !p.is_finite() {
                return Err(format!("nonfinite controlled vertex {v}"));
            }
        }
        Ok(())
    }
}

struct Preliminary {
    follow: Vec<FollowReport>,
    independent: Option<StageReport>,
}

impl BoundPiece {
    fn targets(
        &self,
        values: &[f32],
        projection: &Projection<'_>,
    ) -> Result<(Vec<DVec2>, Preliminary), String> {
        let mut positions: Vec<_> = self
            .mesh
            .positions
            .iter()
            .map(|&p| Vec2::from(p).as_dvec2())
            .collect();
        for h in &self.mesh.handles {
            positions[h.vertex] = Vec2::from(h.target).as_dvec2();
        }
        let canvas = self
            .mesh
            .registered_canvas
            .ok_or("unregistered sheet mesh")?;
        let mut follow = Vec::with_capacity(self.follow.len());
        for (i, binding) in self.follow.iter().enumerate() {
            follow.push(
                binding
                    .apply(&mut positions, canvas, projection)
                    .map_err(|e| format!("follow {i}: {e}"))?,
            );
        }
        for c in &self.controls {
            c.apply(values, &mut positions)?;
        }
        let independent = if let Some(pass) = &self.independent {
            let mut mesh = self.mesh.clone();
            mesh.drawing = None;
            mesh.handles.clone_from(&pass.handles);
            position_handles(&mut mesh, &positions);
            let mut natural =
                warp::solve(&mesh).map_err(|e| format!("independent deformation: {e}"))?;
            for &v in &pass.free_points {
                positions[v] = Vec2::from(natural.positions[v]).as_dvec2();
            }
            Some(StageReport::collect(&mut natural, &self.component_sizes)?)
        } else {
            None
        };
        Ok((
            positions,
            Preliminary {
                follow,
                independent,
            },
        ))
    }
}

fn position_handles(mesh: &mut warp::Request, targets: &[DVec2]) {
    for handle in &mut mesh.handles {
        handle.target = targets[handle.vertex].as_vec2().to_array();
    }
}

fn diameter(points: &[DVec2]) -> f64 {
    let mut widest = 0.0_f64;
    for (i, &a) in points.iter().enumerate() {
        for &b in &points[i + 1..] {
            widest = widest.max(a.distance(b));
        }
    }
    widest
}

impl BoundSeam {
    fn join(&self, targets: &mut [Vec<DVec2>]) -> Result<Vec<DVec2>, String> {
        let mut requested = Vec::with_capacity(self.points.len());
        let mut center = DVec2::ZERO;
        for p in &self.points {
            let point = targets[p.piece][p.vertex];
            if !point.as_vec2().is_finite() {
                return Err(format!("{}: seam request exceeds f32 range", self.id));
            }
            requested.push(point);
            center += point * p.influence;
        }
        if !center.is_finite() {
            return Err(format!("{}: nonfinite seam target", self.id));
        }
        if self.strength == 0. {
            return Ok(requested);
        }
        for p in &self.points {
            let position = &mut targets[p.piece][p.vertex];
            // Set all hard pins to the identical value before rounding to f32.
            *position = if self.strength == 1. {
                center
            } else {
                position.lerp(center, self.strength)
            };
        }
        Ok(requested)
    }

    fn residual(&self, requested: &[DVec2], solved: &[Vec<[f32; 2]>]) -> Result<Residual, String> {
        let actual: Vec<_> = self
            .points
            .iter()
            .map(|p| Vec2::from(solved[p.piece][p.vertex]).as_dvec2())
            .collect();
        let max_gap_px = diameter(&actual);
        if self.strength == 1. && max_gap_px != 0. {
            return Err(format!(
                "{}: solved seam opened by {max_gap_px} px",
                self.id
            ));
        }
        Ok(Residual {
            id: self.id.clone(),
            pre_join_gap_px: diameter(requested),
            max_adjustment_px: requested
                .iter()
                .zip(actual)
                .map(|(&from, to)| from.distance(to))
                .fold(0., f64::max),
            max_gap_px,
        })
    }
}

impl Prepared {
    pub(super) fn solve(
        &self,
        values: &[f32],
        projection: &Projection<'_>,
        doc: Option<&Document>,
        mut proposal: Option<(&mut Proposal, &LayerProjection<'_>)>,
    ) -> Result<Diagnostics, String> {
        if values.len() != self.axis_count || values.iter().any(|v| !v.is_finite()) {
            return Err("sheet requires one finite value per axis".into());
        }
        let mut targets = Vec::with_capacity(self.pieces.len());
        let mut preliminary = Vec::with_capacity(self.pieces.len());
        for p in &self.pieces {
            let (positions, report) = p
                .targets(values, projection)
                .map_err(|e| format!("sheet piece {}: {e}", p.id))?;
            targets.push(positions);
            preliminary.push(report);
        }
        let mut requests = Vec::with_capacity(self.seams.len());
        for seam in &self.seams {
            requests.push(seam.join(&mut targets)?);
        }

        let mut solved = Vec::with_capacity(self.pieces.len());
        let mut anchors = Vec::new();
        let mut pieces = BTreeMap::new();
        for ((piece, targets), initial) in self.pieces.iter().zip(targets).zip(preliminary) {
            let mut mesh = piece.mesh.clone();
            position_handles(&mut mesh, &targets);
            // A registered drawing is rasterized only after inverse projection.
            // A plain drawing retains its original drawing-space path.
            if proposal.is_none() || piece.layer.is_some() {
                mesh.drawing = None;
            } else if mesh.drawing.is_some() && !piece.follow.is_empty() {
                return Err(format!(
                    "sheet piece {}: a drawing with follow needs layer registration for a proposal",
                    piece.id
                ));
            }
            let mut result = if mesh.drawing.is_some() {
                warp::solve_document(
                    &mesh,
                    doc.ok_or("drawing proposal requires an entity source")?,
                )
            } else {
                warp::solve(&mesh)
            }
            .map_err(|e| format!("sheet piece {}: {e}", piece.id))?;
            let solved_report = StageReport::collect(&mut result, &piece.component_sizes)?;
            if let (Some(layer), Some((report, project))) = (&piece.layer, &mut proposal) {
                let (local, drawing, detail) = layer
                    .restore(
                        piece,
                        &result,
                        doc.ok_or("layer proposal requires an entity source")?,
                        *project,
                    )
                    .map_err(|e| format!("sheet piece {}: {e}", piece.id))?;
                mesh = local;
                result.drawing = Some(drawing);
                report.layer_maps.insert(piece.id.clone(), detail);
            }
            solved.push(result.positions);
            anchors.extend(result.anchors.into_iter().map(|a| a.position));
            pieces.insert(
                piece.id.clone(),
                PieceReport {
                    solved: solved_report,
                    independent: initial.independent,
                    follow: initial.follow,
                },
            );
            if let Some((report, _)) = &mut proposal {
                if let Some(d) = result.drawing {
                    let changed = d.mutation.is_some();
                    report.drawings.insert(
                        piece.id.clone(),
                        DrawingScope {
                            source: d.dependency,
                            sampled_beat: *d.beats.first().ok_or("missing drawing beat")?,
                            linked_beats: d.beats,
                            changed,
                        },
                    );
                    if !changed {
                        report.unchanged.push(piece.id.clone());
                        continue;
                    }
                }
                report.warps.insert(piece.id.clone(), mesh);
            }
        }
        let mut residuals = Vec::with_capacity(self.seams.len());
        for (seam, requested) in self.seams.iter().zip(requests) {
            residuals.push(seam.residual(&requested, &solved)?);
        }
        Ok(Diagnostics {
            anchors,
            seams: residuals,
            pieces,
        })
    }
}
