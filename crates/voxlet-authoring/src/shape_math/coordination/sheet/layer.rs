//! A live drawing moves with its parent. Solve in the registered view, then
//! remove the actual parent transform at each end before editing drawing pixels.
use super::{pose::LayerMap, warp, BoundPiece, Document, LayerProjection, StageReport};
use glam::{DVec2, Vec2};
use serde::{Deserialize, Serialize};
use voxlet_compiler::entity::Representation;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Layer {
    pub pose: String,
    /// Unforced action time at which the original mesh was projected.
    pub from_ms: u32,
}

#[derive(Debug, Serialize)]
pub struct LayerReport {
    pub pose: String,
    pub from_ms: u32,
    source: LayerMap,
    target: LayerMap,
    /// Maximum source or solved error, including interpolated anchors.
    pub max_reprojection_px: f64,
    /// Drawing-space checks can detect a collapse absent from the screen path.
    pub local: StageReport,
}

struct Registration {
    local_size: [u32; 2],
    tolerance: f64,
    worst: f64,
}

impl Registration {
    fn check(&mut self, expected: DVec2, measured: DVec2) -> Result<(), String> {
        let error = expected.distance(measured);
        if !error.is_finite() || error > self.tolerance {
            return Err(format!(
                "layer reprojection error {error} px exceeds {} px",
                self.tolerance
            ));
        }
        self.worst = self.worst.max(error);
        Ok(())
    }

    fn local(&mut self, map: &LayerMap, screen: [f32; 2]) -> Result<[f32; 2], String> {
        let p = Vec2::from(screen).as_dvec2();
        let mut q = map.unproject(p).as_vec2().as_dvec2();
        if !q.is_finite() {
            return Err("nonfinite layer inverse".into());
        }
        if !warp::inside(q, self.local_size) {
            // Recover an exact canvas edge only if its forward projection
            // rounds to the identical input. Never crop a displaced vertex.
            let edge = q.clamp(DVec2::ZERO, DVec2::from(self.local_size.map(f64::from)));
            if map.project(edge).as_vec2().to_array() != screen {
                return Err("inverse projection outside the drawing canvas".into());
            }
            q = edge;
        }
        self.check(p, map.project(q))?;
        Ok(q.as_vec2().to_array())
    }

    fn anchor(
        &mut self,
        source: &LayerMap,
        target: &LayerMap,
        screen: [f32; 2],
        attachment: &warp::Attachment,
        rest: [DVec2; 3],
        posed: [DVec2; 3],
    ) -> Result<[f32; 2], String> {
        let from = Vec2::from(screen).as_dvec2();
        let to = DVec2::from(attachment.position);
        let error = |p: Vec2| {
            let q = p.as_dvec2();
            if !warp::inside(q, self.local_size) {
                return None;
            }
            let weights = warp::weights(rest, q)?;
            let a = from.distance(source.project(q));
            let b = to.distance(target.project(warp::interpolate(posed, weights)));
            (a <= self.tolerance && b <= self.tolerance).then_some(a.max(b))
        };
        // Preserve the direct f32 inverse whenever possible. Rounding the
        // vertices independently can put a true edge midpoint outside its
        // original triangle. In that case try only the 3x3 f32 neighborhood
        // of its material position in the already rounded triangle.
        let direct = source.unproject(from).as_vec2();
        let chosen = if error(direct).is_some() {
            direct
        } else {
            let center = warp::interpolate(rest, attachment.barycentric).as_vec2();
            let neighbors = |x: f32| [x, x.next_down(), x.next_up()];
            neighbors(center.x)
                .into_iter()
                .flat_map(|x| neighbors(center.y).map(|y| Vec2::new(x, y)))
                .filter_map(|p| error(p).map(|e| (p, e)))
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .ok_or_else(|| {
                    format!(
                        "{}: no in-face anchor meets layer reprojection limits",
                        attachment.id
                    )
                })?
                .0
        };
        self.check(from, source.project(chosen.as_dvec2()))?;
        Ok(chosen.to_array())
    }
}

impl Layer {
    pub(super) fn restore(
        &self,
        piece: &BoundPiece,
        screen: &warp::Output,
        doc: &Document,
        project: &LayerProjection<'_>,
    ) -> Result<(warp::Request, warp::DrawingProposal, LayerReport), String> {
        let mut mesh = piece.mesh.clone();
        let drawing = mesh.drawing.as_ref().ok_or("layer requires a drawing")?;
        let Some(Representation::Pixels(art)) = doc.representations.get(&drawing.rep) else {
            return Err("layer requires a pixel representation".into());
        };
        let (source, target) = project(&self.pose, self.from_ms, drawing)?;
        let [w, h] = mesh
            .registered_canvas
            .ok_or("missing registered view size")?;
        let mut registration = Registration {
            local_size: art.canvas.map(u32::from),
            tolerance: (8. * f64::from(f32::EPSILON) * f64::from(w.max(h))).min(1. / 64.),
            worst: 0.,
        };
        mesh.registered_canvas = Some(registration.local_size);
        for p in &mut mesh.positions {
            *p = registration.local(&source, *p)?;
        }
        // Every solved vertex is fixed. Solving only the previous handles
        // again under a different metric could change interior landmarks.
        mesh.handles.clear();
        for (vertex, &projected) in screen.positions.iter().enumerate() {
            let original = mesh.positions[vertex];
            let reposed = target.project(Vec2::from(original).as_dvec2());
            let position = if reposed.as_vec2().to_array() == projected {
                // The parent's movement already explains this vertex.
                original
            } else {
                registration.local(&target, projected)?
            };
            mesh.handles.push(warp::Handle {
                vertex,
                target: position,
            });
        }
        for (a, view) in mesh.anchors.iter_mut().zip(&screen.anchors) {
            let tri = mesh.triangles[view.triangle];
            a.source = registration.anchor(
                &source,
                &target,
                a.source,
                view,
                tri.map(|v| Vec2::from(mesh.positions[v]).as_dvec2()),
                tri.map(|v| Vec2::from(mesh.handles[v].target).as_dvec2()),
            )?;
        }
        let mut solved = warp::solve_document(&mesh, doc)?;
        for (&view, &local) in screen.positions.iter().zip(&solved.positions) {
            registration.check(
                Vec2::from(view).as_dvec2(),
                target.project(Vec2::from(local).as_dvec2()),
            )?;
        }
        for (view, local) in screen.anchors.iter().zip(&solved.anchors) {
            registration.check(
                DVec2::from(view.position),
                target.project(DVec2::from(local.position)),
            )?;
        }
        let report = LayerReport {
            pose: self.pose.clone(),
            from_ms: self.from_ms,
            source,
            target,
            max_reprojection_px: registration.worst,
            local: StageReport::collect(&mut solved, &piece.component_sizes)?,
        };
        let edit = solved
            .drawing
            .ok_or("missing registered drawing proposal")?;
        Ok((mesh, edit, report))
    }
}
