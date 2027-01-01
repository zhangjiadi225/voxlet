use super::{
    warp, BoundPiece, BoundSeam, Control, Document, Endpoint, Group, Piece, Prepared, Transform,
};
use crate::shape_math::source;
use glam::DVec2;
use std::collections::{BTreeMap, BTreeSet};
use voxlet_compiler::entity::{Lock, Representation};

fn name(id: &str) -> bool {
    super::super::name(id).is_ok() && !id.chars().any(char::is_control)
}

fn point(p: [f32; 2]) -> DVec2 {
    DVec2::from(p.map(f64::from))
}

fn solve_work(m: &warp::Request) -> u64 {
    let t = m.triangles.len() as u64;
    let links = m.positions.len() as u64 + 3 * t;
    let mut work = links * (1 + u64::from(m.arap_steps))
        + t * (1 + m.anchors.len() as u64)
        + (t * (t - 1)).min(16_000_000);
    if m.linear_contact.is_some() {
        work += (links * (links - 1) / 2).min(8_000_000);
    }
    work
}

/// Bound the amount cloned before the outer search reserves its sample budget.
/// Work is a relative cost, including both embedding checks and anchor lookup.
/// The warp solver retains its separate iteration and intersection limits.
fn cost(group: &Group) -> Result<u64, String> {
    if !name(&group.canvas) || group.size.contains(&0) || !(1..=256).contains(&group.pieces.len()) {
        return Err("sheet needs a named nonempty canvas and 1..256 pieces".into());
    }
    let mut items = 0u64;
    let mut work = 0u64;
    for p in &group.pieces {
        let m = &p.mesh;
        let n = m.positions.len() as u64;
        let t = m.triangles.len() as u64;
        if !(3..=8192).contains(&n)
            || !(1..=16384).contains(&t)
            || m.handles.len() > m.positions.len()
            || (!m.stiffness.is_empty() && m.stiffness.len() != m.triangles.len())
            || m.anchors.len() > 2048
            || m.arap_steps > 16
        {
            return Err(format!("{}: mesh exceeds warp limits", p.id));
        }
        items += n + t + m.anchors.len() as u64;
        for follow in &p.follow {
            items += 1 + follow.vertices.len() as u64 + follow.points.len() as u64;
            work += 8 + 12 * follow.points.len() as u64 + 3 * follow.vertices.len() as u64;
        }
        for c in &p.controls {
            items += 1 + c.vertices.len() as u64 + c.factors.len() as u64;
        }
        work += solve_work(m);
    }
    for seam in &group.seams {
        let n = seam.points.len() as u64;
        if !(2..=group.pieces.len() as u64).contains(&n) {
            return Err("seams require points on at least two distinct pieces".into());
        }
        items += n;
        // Pairwise diameters both before and after the weld.
        work += n * (n - 1);
    }
    if items > 262_144 {
        return Err("sheet mesh and control binding budget exceeded".into());
    }
    Ok(items + work)
}

impl Control {
    fn bind(
        &self,
        axes: &BTreeMap<&str, usize>,
        used: &mut BTreeSet<usize>,
        vertices: &mut BTreeSet<usize>,
        n: usize,
    ) -> Result<Transform, String> {
        let translate = DVec2::from(self.translate);
        let pivot = DVec2::from(self.pivot.unwrap_or_default());
        if self.vertices.is_empty()
            || self.factors.is_empty()
            || !translate.is_finite()
            || !pivot.is_finite()
            || !self.rotate_deg.is_finite()
            || (self.rotate_deg != 0. && self.pivot.is_none())
            || (self.rotate_deg == 0. && translate == DVec2::ZERO)
        {
            return Err(
                "control needs vertices, factors and a finite displacement or rotation with pivot"
                    .into(),
            );
        }
        let mut unique = BTreeSet::new();
        for &v in &self.vertices {
            if v >= n || !unique.insert(v) {
                return Err(format!("invalid or repeated control vertex {v}"));
            }
        }
        vertices.extend(unique);
        let mut factors = Vec::with_capacity(self.factors.len());
        for id in &self.factors {
            let &i = axes
                .get(id.as_str())
                .ok_or_else(|| format!("unknown sheet axis {id}"))?;
            factors.push(i);
            used.insert(i);
        }
        Ok(Transform {
            vertices: self.vertices.clone(),
            factors,
            translate,
            pivot,
            rotate_deg: self.rotate_deg,
        })
    }
}

fn seams(
    group: &Group,
    indices: &BTreeMap<&str, usize>,
    vertices: &mut [BTreeMap<usize, bool>],
) -> Result<Vec<BoundSeam>, String> {
    let mut ids = BTreeSet::new();
    let mut bound = Vec::with_capacity(group.seams.len());
    for seam in &group.seams {
        let total: f64 = seam.points.iter().map(|p| p.weight).sum();
        if !name(&seam.id)
            || !ids.insert(&seam.id)
            || !(0.0..=1.).contains(&seam.strength)
            || !total.is_finite()
            || total <= 0.
        {
            return Err(
                "sheet seams need unique IDs, strength in [0,1] and positive total weight".into(),
            );
        }
        let mut pieces = BTreeSet::new();
        let mut points = Vec::with_capacity(seam.points.len());
        for pin in &seam.points {
            let &piece = indices
                .get(pin.piece.as_str())
                .ok_or_else(|| format!("{}: unknown seam piece {}", seam.id, pin.piece))?;
            if pin.weight < 0.
                || !pieces.insert(piece)
                || pin.vertex >= group.pieces[piece].mesh.positions.len()
                || vertices[piece]
                    .insert(pin.vertex, seam.strength > 0.)
                    .is_some()
            {
                return Err(format!(
                    "{}: need one point per piece, nonnegative weights and disjoint seams",
                    seam.id
                ));
            }
            points.push(Endpoint {
                piece,
                vertex: pin.vertex,
                influence: pin.weight / total,
            });
        }
        bound.push(BoundSeam {
            id: seam.id.clone(),
            points,
            strength: seam.strength,
        });
    }
    Ok(bound)
}

impl Piece {
    fn bind(
        &self,
        size: [u32; 2],
        axes: &BTreeMap<&str, usize>,
        used: &mut BTreeSet<usize>,
        pins: &BTreeMap<usize, bool>,
    ) -> Result<BoundPiece, String> {
        let m = &self.mesh;
        let n = m.positions.len();
        if let Some(layer) = &self.layer {
            if m.drawing.is_none()
                || !name(&layer.pose)
                || self.follow.iter().any(|f| f.from_ms != layer.from_ms)
            {
                return Err(
                    "layer requires a drawing, a pose and the same from_ms as every follow".into(),
                );
            }
        }
        if m.registered_canvas.is_some_and(|canvas| canvas != size)
            || m.positions.iter().any(|&p| !warp::inside(point(p), size))
            || m.triangles.iter().flatten().any(|&i| i >= n)
            || m.anchors
                .iter()
                .any(|a| !warp::inside(point(a.source), size))
        {
            return Err("invalid source geometry or mismatched canvas".into());
        }
        let mut controls = Vec::with_capacity(self.controls.len());
        let mut vertices = BTreeSet::new();
        for (i, follow) in self.follow.iter().enumerate() {
            follow
                .bind(n, &mut vertices)
                .map_err(|e| format!("follow {i}: {e}"))?;
        }
        for c in &self.controls {
            controls.push(c.bind(axes, used, &mut vertices, n)?);
        }
        let mut handles = BTreeSet::new();
        for h in &m.handles {
            if h.vertex >= n || !handles.insert(h.vertex) || !warp::inside(point(h.target), size) {
                return Err("invalid or duplicate initial handle".into());
            }
            vertices.remove(&h.vertex);
        }
        let mut mesh = m.clone();
        mesh.registered_canvas = Some(size);
        for vertex in vertices {
            mesh.handles.push(warp::Handle {
                vertex,
                target: mesh.positions[vertex],
            });
        }
        let (component_sizes, independent) = super::components::bind(&mut mesh, pins);
        Ok(BoundPiece {
            id: self.id.clone(),
            mesh,
            layer: self.layer.clone(),
            follow: self.follow.clone(),
            controls,
            component_sizes,
            independent,
        })
    }
}

/// Check identity without decoding images during the parameter search.
/// A loop's terminal drawing addresses the same edit as the first beat.
fn drawing(
    doc: &Document,
    d: &warp::Drawing,
    size: Option<[u32; 2]>,
) -> Result<((String, String), [u32; 2]), String> {
    let Some(Representation::Pixels(art)) = doc.representations.get(&d.rep) else {
        return Err("sheet drawing expects a pixel representation".into());
    };
    let canvas = art.canvas.map(u32::from);
    if size.is_some_and(|s| s != canvas) {
        return Err("sheet canvas differs from drawing".into());
    }
    let live = art
        .live
        .as_ref()
        .ok_or("sheet drawing requires live layers")?;
    let layer = live
        .layers
        .iter()
        .find(|l| l.part == d.part)
        .ok_or("unknown sheet layer")?;
    let action = doc.actions.get(&d.action).ok_or("unknown sheet action")?;
    if d.beat >= action.beats_ms.len()
        || !name(&d.tile)
        || d.tile.contains(['/', '\\', ':'])
        || matches!(d.tile.as_str(), "." | "..")
    {
        return Err("invalid sheet drawing beat or destination".into());
    }
    source::unlocked(doc, &d.part, Lock::Color)?;
    let key = match layer.keys.get(&d.action) {
        Some(keys) => *keys.get(d.beat).ok_or("missing drawing key")?,
        None => Default::default(),
    };
    if key.hidden
        || layer.frames.get(usize::from(key.frame)) != Some(&d.expected_tile)
        || !live.tiles.contains_key(&d.expected_tile)
    {
        return Err("hidden or mismatched sheet drawing".into());
    }
    let beat = action.sampled_beat(d.beat);
    let keys = (
        serde_json::to_string(&(&d.rep, &d.part, &d.action, beat)).map_err(|e| e.to_string())?,
        serde_json::to_string(&(&d.rep, &d.tile)).map_err(|e| e.to_string())?,
    );
    Ok((keys, canvas))
}

/// Estimate the two raster passes using the original triangle footprints.
/// The selected pose still pays the rasterizer's actual per-pixel limits.
fn raster_work(m: &warp::Request, [w, h]: [u32; 2]) -> u64 {
    let mut work = u64::from(w) * u64::from(h);
    for tri in &m.triangles {
        let [a, b, c] = tri.map(|v| point(m.positions[v]));
        let extent = a.max(b).max(c).ceil() - a.min(b).min(c).floor();
        work += 2 * (extent.x * extent.y) as u64;
    }
    work
}

pub(super) fn prepare(
    group: &Group,
    axes: &[String],
    doc: Option<&Document>,
) -> Result<Prepared, String> {
    let mut work = cost(group)?;
    let mut names = BTreeMap::new();
    for (i, id) in axes.iter().enumerate() {
        if !name(id) || names.insert(id.as_str(), i).is_some() {
            return Err("sheet axes require distinct nonempty names".into());
        }
    }
    let mut indices = BTreeMap::new();
    let mut markers = BTreeSet::new();
    for (i, p) in group.pieces.iter().enumerate() {
        if !name(&p.id) || indices.insert(p.id.as_str(), i).is_some() {
            return Err("sheet pieces require distinct nonempty IDs".into());
        }
        for a in &p.mesh.anchors {
            if !name(&a.id) || !markers.insert(&a.id) {
                return Err("sheet anchor IDs must be unique across meshes".into());
            }
        }
    }
    let mut vertices = vec![BTreeMap::new(); group.pieces.len()];
    let seams = seams(group, &indices, &mut vertices)?;
    let mut pieces = Vec::with_capacity(group.pieces.len());
    let mut used = BTreeSet::new();
    let mut drawing_keys = Vec::new();
    let mut drawing_work = 0;
    let mut beats = BTreeSet::new();
    let mut tiles = BTreeSet::new();
    for (p, pins) in group.pieces.iter().zip(&vertices) {
        let piece = p
            .bind(group.size, &names, &mut used, pins)
            .map_err(|e| format!("sheet piece {}: {e}", p.id))?;
        if piece.independent.is_some() {
            work += solve_work(&p.mesh);
        }
        if let Some(d) = &p.mesh.drawing {
            let projected = p.layer.is_some() || !p.follow.is_empty();
            let (keys, canvas) = drawing(
                doc.ok_or("sheet drawing requires an entity source")?,
                d,
                (!projected).then_some(group.size),
            )?;
            if !beats.insert(keys.0.clone()) || !tiles.insert(keys.1.clone()) {
                return Err("sheet would reuse a drawing beat or destination tile".into());
            }
            drawing_keys.push(keys);
            drawing_work += if projected {
                // Screen triangles have no fixed local footprint. Estimate the
                // two passes plus decode in drawing pixels, independent of zoom.
                3 * u64::from(canvas[0]) * u64::from(canvas[1])
            } else {
                raster_work(&p.mesh, canvas)
            };
        }
        pieces.push(piece);
    }
    Ok(Prepared {
        canvas: group.canvas.clone(),
        axis_count: axes.len(),
        used: used.into_iter().map(|i| axes[i].clone()).collect(),
        pieces,
        seams,
        drawing_keys,
        work,
        drawing_work,
    })
}
