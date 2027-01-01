//! Bind landmark identities once. A name resolves to exactly one point on one
//! space. Cross-view quantities are compared only after per-view measurement.
mod centroids;

use super::{name, pose, sheet, Request};
use glam::DVec3;
use serde::Serialize;
use serde_json::{json, Value};
use std::{
    borrow::Borrow,
    collections::{BTreeMap, BTreeSet},
};
use voxlet_compiler::entity::{Document, Product};

#[derive(Serialize)]
pub(super) struct JointControl {
    pub control: String,
    pub max_deg: f32,
    pub fixed_initial: bool,
}

#[derive(Serialize)]
pub(super) struct Binding {
    id: String,
    pub pose: bool,
    pub channels: Vec<String>,
    pub joint_controls: Vec<JointControl>,
    signals: BTreeMap<String, String>,
    progress_signals: Vec<String>,
    units: &'static str,
    seam_count: usize,
    require_in_frame: bool,
    pub dimension: usize,
    // A camera without explicit canvas registration never matches a drawing.
    canvas: Option<String>,
    markers: Vec<String>,
    centroids: Vec<String>,
}

#[derive(Default)]
pub(super) struct Layout {
    pub index: BTreeMap<String, usize>,
    pub ids: Vec<String>,
    pub groups: Vec<usize>,
    pub seams: BTreeMap<(String, String), usize>,
    dimensions: Vec<usize>,
    spaces: Vec<usize>,
    canvases: BTreeMap<String, ([u32; 2], usize)>,
}

impl Layout {
    fn add(&mut self, b: &Binding, group: usize, size: Option<[u32; 2]>) -> Result<(), String> {
        let space = if let Some(canvas) = &b.canvas {
            name(canvas)?;
            let size = size.ok_or("registered canvas is missing its dimensions")?;
            let (other, space) = *self.canvases.entry(canvas.clone()).or_insert((size, group));
            if size != other {
                return Err(format!("canvas {canvas} has inconsistent dimensions"));
            }
            space
        } else {
            group
        };
        for id in &b.markers {
            name(id)?;
            let i = self.ids.len();
            if self.index.insert(id.clone(), i).is_some() {
                return Err(format!("duplicate marker {id}"));
            }
            self.ids.push(id.clone());
            self.groups.push(group);
            self.dimensions.push(b.dimension);
            self.spaces.push(space);
        }
        Ok(())
    }

    pub fn dimension(&self, indices: &[usize]) -> Result<usize, String> {
        let &i = indices.first().ok_or("empty measurement")?;
        if !indices.iter().all(|&j| self.spaces[i] == self.spaces[j]) {
            return Err("measure points in one pose or explicitly co-registered canvas".into());
        }
        Ok(self.dimensions[i])
    }
}

pub(super) struct Scene<'a> {
    pub layout: Layout,
    centers: Vec<centroids::Center>,
    pub bindings: Vec<Binding>,
    poses: Vec<pose::Prepared<'a>>,
    worlds: pose::Worlds,
    sheets: Vec<sheet::Prepared>,
    pub work: u64,
    pub drawing_work: u64,
    reference: BTreeMap<u32, usize>,
    pub clip: Vec<Frame>,
    pub baseline: Vec<Frame>,
}

pub(super) struct Frame {
    pub points: Vec<Option<DVec3>>,
    pub branches: Vec<String>,
    pub seams: Vec<Option<sheet::Residual>>,
    pub issues: Vec<String>,
    pub signals: super::Values,
    pub warnings: Vec<String>,
    pub evidence: Option<Value>,
}

impl Frame {
    pub fn geometry(&self) -> Self {
        Self {
            points: self.points.clone(),
            seams: self.seams.clone(),
            issues: Vec::new(),
            signals: BTreeMap::new(),
            warnings: Vec::new(),
            branches: Vec::new(),
            evidence: None,
        }
    }
}

impl<'a> Scene<'a> {
    pub fn new<'r, P: Borrow<Product>>(
        input: &'r Request,
        names: &[String],
        doc: Option<&Document>,
        products: &'a BTreeMap<String, P>,
        shared: &pose::SharedJoints<'r>,
    ) -> Result<Self, String> {
        let mut layout = Layout::default();
        let mut worlds = pose::Worlds::default();
        let addresses = pose::Addresses::new(&input.poses, products, &mut worlds)?;
        let mut poses = Vec::new();
        let mut sheets = Vec::new();
        let mut bindings = Vec::new();
        let mut work = 0u64;
        let mut drawing_work = 0u64;
        let mut cameras = BTreeMap::new();
        for (id, group) in &input.poses {
            if let (Some(camera), Some(canvas)) = (&group.camera, &group.canvas) {
                if cameras.insert(canvas, camera).is_some_and(|c| c != camera) {
                    return Err(format!(
                        "canvas {canvas} is associated with different cameras"
                    ));
                }
            }
            let product: &Product = products.get(&group.rep).ok_or("missing product")?.borrow();
            let resolved = shared.group(group);
            let mut pose = addresses.prepare(
                &resolved,
                names,
                doc.ok_or("poses need an entity")?,
                product,
                &input.times_ms,
                &mut worlds,
            )?;
            let mut signals = BTreeMap::new();
            let mut progress_signals = Vec::new();
            for (key, signal) in &input.signals {
                if &signal.pose == id {
                    if let Some(param) = &signal.param {
                        pose.read_unforced(param);
                        signals.insert(key.clone(), param.clone());
                    } else {
                        progress_signals.push(key.clone());
                    }
                }
            }
            let binding = Binding {
                id: id.clone(),
                centroids: Vec::new(),
                signals,
                progress_signals,
                pose: true,
                require_in_frame: group.require_in_frame,
                seam_count: 0,
                dimension: pose.dimension(),
                units: pose.units(),
                channels: pose.used(),
                joint_controls: pose
                    .joint_bounds()
                    .into_iter()
                    .map(|(control, max_deg, fixed_initial)| JointControl {
                        control,
                        max_deg,
                        fixed_initial,
                    })
                    .collect(),
                markers: group.markers.keys().cloned().collect(),
                canvas: group.canvas.clone(),
            };
            layout.add(
                &binding,
                bindings.len(),
                group.camera.as_ref().map(|c| c.size),
            )?;
            work = work.saturating_add(pose.work());
            bindings.push(binding);
            poses.push(pose);
        }
        let mut beats = BTreeSet::new();
        let mut tiles = BTreeSet::new();
        let mut drawings = BTreeSet::new();
        let mut components = 0usize;
        for group in &input.sheets {
            let id = &group.canvas;
            if !drawings.insert(id) || input.poses.contains_key(id) {
                return Err(format!("use a distinct sheet group name for {id}"));
            }
            let sheet = sheet::prepare(group, names, doc)?;
            components = components.saturating_add(sheet.component_count());
            if components.saturating_mul(input.times_ms.len()) > 65536 {
                return Err("at most 65536 solved mesh components across all times".into());
            }
            for piece in &group.pieces {
                if let Some(layer) = &piece.layer {
                    let Some(d) = &piece.mesh.drawing else {
                        return Err("a layer registration requires a drawing".into());
                    };
                    let i = input
                        .poses
                        .keys()
                        .position(|id| id == &layer.pose)
                        .ok_or("unknown layer registration pose")?;
                    let source = &input.poses[&layer.pose];
                    if source.canvas.as_ref() != Some(id)
                        || source.action != d.action
                        || source.rep != d.rep
                        || !input.times_ms.contains(&layer.from_ms)
                    {
                        return Err(format!(
                            "{} needs the same registered layer, action and reference time",
                            piece.id
                        ));
                    }
                    // Two isolated observations, plus a second geometric solve
                    // after the sheet is mapped back into the layer's pixels.
                    drawing_work = drawing_work.saturating_add(poses[i].work().saturating_mul(2));
                }
            }
            if group.pieces.iter().any(|p| p.layer.is_some()) {
                drawing_work = drawing_work.saturating_add(sheet.work());
            }
            for link in group.pieces.iter().flat_map(|p| &p.follow) {
                if input.times_ms.binary_search(&link.from_ms).is_err() {
                    return Err("follow.from_ms must identify a requested clip time".into());
                }
                let mut source = None;
                for marker in &link.points {
                    let &i = layout
                        .index
                        .get(marker)
                        .ok_or_else(|| format!("unknown projection {marker}"))?;
                    let owner = layout.groups[i];
                    let binding = &bindings[owner];
                    if !binding.pose
                        || binding.canvas.as_ref() != Some(id)
                        || source.is_some_and(|other| other != owner)
                    {
                        return Err(format!(
                            "{marker} needs one co-registered source pose for this follow group"
                        ));
                    }
                    source = Some(owner);
                }
            }
            for seam in &group.seams {
                let idx = layout.seams.len();
                if layout
                    .seams
                    .insert((id.clone(), seam.id.clone()), idx)
                    .is_some()
                {
                    return Err("duplicate seam".into());
                }
            }
            for (beat, tile) in sheet.drawing_keys() {
                if !beats.insert(beat) || !tiles.insert(tile) {
                    return Err("multiple drawings would change the same beat or tile".into());
                }
            }
            let binding = Binding {
                id: id.clone(),
                centroids: Vec::new(),
                pose: false,
                signals: BTreeMap::new(),
                progress_signals: Vec::new(),
                require_in_frame: false,
                seam_count: group.seams.len(),
                dimension: 2,
                units: "canvas_px",
                channels: sheet.used(),
                joint_controls: Vec::new(),
                markers: sheet.ids(),
                canvas: Some(id.clone()),
            };
            layout.add(&binding, bindings.len(), Some(group.size))?;
            work = work.saturating_add(sheet.work());
            drawing_work = drawing_work.saturating_add(sheet.drawing_work());
            bindings.push(binding);
            sheets.push(sheet);
        }
        let centers = layout.centers(input, &mut bindings)?;
        work = work.saturating_add(layout.ids.len() as u64);
        for center in &centers {
            work = work.saturating_add(center.work());
        }
        Ok(Self {
            centers,
            layout,
            bindings,
            poses,
            worlds,
            sheets,
            work,
            drawing_work,
            reference: BTreeMap::new(),
            clip: Vec::new(),
            baseline: Vec::new(),
        })
    }

    /// Capture baseline projections once. The solver may move the same marker
    /// many times and must never change the drawing's point of attachment.
    pub fn capture(&mut self, times: &[u32], frames: &[Frame]) {
        self.reference = times
            .iter()
            .copied()
            .enumerate()
            .map(|(i, t)| (t, i))
            .collect();
        self.clip = frames.iter().map(Frame::geometry).collect();
    }

    fn projection(
        &self,
        current: &[Option<DVec3>],
        id: &str,
        time: u32,
    ) -> Result<([f64; 2], [f64; 2]), String> {
        let &i = self
            .layout
            .index
            .get(id)
            .ok_or("missing projected landmark")?;
        let binding = &self.bindings[self.layout.groups[i]];
        let canvas = binding.canvas.as_ref().ok_or("unregistered projection")?;
        let (size, _) = self.layout.canvases[canvas];
        let project = |p: Option<DVec3>| {
            let p = p.ok_or_else(|| format!("{id} has no supported position"))?;
            if !(0.0..f64::from(size[0])).contains(&p.x)
                || !(0.0..f64::from(size[1])).contains(&p.y)
            {
                return Err(format!("{id} is outside the registered canvas"));
            }
            Ok(p.truncate().to_array())
        };
        let reference = self
            .reference
            .get(&time)
            .ok_or("missing reference projection")?;
        Ok((
            project(self.clip[*reference].points[i])?,
            project(current[i])?,
        ))
    }

    pub fn observe(
        &mut self,
        index: usize,
        q: Option<&[f32]>,
        detail: bool,
    ) -> Result<Frame, String> {
        let mut points = Vec::with_capacity(self.layout.ids.len());
        let mut branches = Vec::new();
        let mut seams = Vec::with_capacity(self.layout.seams.len());
        let mut issues = Vec::new();
        let mut signals = BTreeMap::new();
        let mut warnings = Vec::new();
        let mut evidence = BTreeMap::new();
        for (pose, binding) in self.poses.iter_mut().zip(&self.bindings) {
            let observation = pose.observe(index, q, &mut self.worlds)?;
            if q.is_none() {
                for (id, param) in &binding.signals {
                    signals.insert(id.clone(), observation.signal(param)?);
                }
                for id in &binding.progress_signals {
                    signals.insert(id.clone(), observation.clip_progress()?);
                }
            }
            if observation.has_uncovered() {
                issues.push(format!("{} has uncovered view drivers", binding.id));
            }
            let outside = if binding.require_in_frame {
                observation.outside_canvas.iter().collect::<BTreeSet<_>>()
            } else {
                BTreeSet::new()
            };
            if binding.require_in_frame && observation.points.values().any(Option::is_none) {
                issues.push(format!("{} has missing required image markers", binding.id));
            }
            if !outside.is_empty() {
                issues.push(format!(
                    "{} has required markers outside the image",
                    binding.id
                ));
            }
            for id in &binding.markers {
                let value = observation
                    .points
                    .get(id)
                    .ok_or("missing pose marker result")?;
                // Keep diagnostic positions in the detailed observation. Exclude
                // unsupported positions from all trusted metric ranges.
                points.push(if observation.has_uncovered() || outside.contains(id) {
                    None
                } else {
                    value.map(DVec3::from)
                });
            }
            if detail {
                evidence.insert(&binding.id, json!(&observation));
            }
            // The count keeps variable-length branch records unambiguous.
            branches.push(observation.branch.len().to_string());
            branches.extend(observation.branch);
        }
        for (sheet, binding) in self.sheets.iter().zip(&self.bindings[self.poses.len()..]) {
            if let Some(values) = q {
                let result =
                    sheet.diagnostics(values, &|id, time| self.projection(&points, id, time));
                match result {
                    Ok(report) => {
                        let rows = report.anchors;
                        let diagnostics = report.seams;
                        for (id, part) in &report.pieces {
                            part.append_branch(&mut branches);
                            if part.warning() {
                                warnings.push(format!("{} / {id}", binding.id));
                            }
                        }
                        if rows.len() != binding.markers.len() {
                            return Err("inconsistent sheet anchors".into());
                        }
                        points.extend(rows.iter().map(|&[x, y]| Some(DVec3::new(x, y, 0.))));
                        if detail {
                            let anchors =
                                binding.markers.iter().zip(rows).collect::<BTreeMap<_, _>>();
                            evidence.insert(
                                &binding.id,
                                json!({"anchors":anchors,"seams":&diagnostics,"pieces":report.pieces}),
                            );
                        }
                        seams.extend(diagnostics.into_iter().map(Some));
                        continue;
                    }
                    Err(error) => issues.push(format!("{}: {error}", binding.id)),
                }
            }
            // Unforced clip evidence deliberately contains no synthetic drawings.
            points.resize(points.len() + binding.markers.len(), None);
            seams.resize(seams.len() + binding.seam_count, None);
        }
        // Appended in the BTreeMap order used by detail() and Layout::centers.
        for center in &self.centers {
            points.push(center.position(&points));
        }
        if points.iter().flatten().any(|p| !p.is_finite()) {
            return Err("non-finite landmark".into());
        }
        if seams.len() != self.layout.seams.len() {
            return Err("inconsistent seam report".into());
        }
        Ok(Frame {
            points,
            branches,
            seams,
            issues,
            signals,
            warnings,
            evidence: detail.then(|| json!(evidence)),
        })
    }

    pub fn parameter_knots(&self) -> impl Iterator<Item = pose::ParameterKnot> + '_ {
        self.poses.iter().flat_map(|pose| pose.parameter_knots())
    }

    pub fn propose(
        &mut self,
        input: &Request,
        index: usize,
        values: &[f32],
        doc: Option<&Document>,
        frame: &Frame,
    ) -> Result<Vec<sheet::Proposal>, String> {
        let mut outputs = Vec::new();
        for (sheet, group) in self.sheets.iter().zip(&input.sheets) {
            let mut maps = BTreeMap::new();
            let projected = input
                .poses
                .values()
                .any(|g| g.canvas.as_ref() == Some(&group.canvas));
            for piece in &group.pieces {
                let Some(d) = &piece.mesh.drawing else {
                    continue;
                };
                let Some(layer) = &piece.layer else {
                    if projected {
                        return Err(format!(
                            "{}: registered drawings need layer.pose and layer.from_ms",
                            piece.id
                        ));
                    }
                    continue;
                };
                let doc = doc.ok_or("layer registration needs a document")?;
                let from = *self
                    .reference
                    .get(&layer.from_ms)
                    .ok_or("missing layer reference")?;
                let owner = input
                    .poses
                    .keys()
                    .position(|id| id == &layer.pose)
                    .ok_or("missing layer pose")?;
                let pose = &self.poses[owner];
                let source = pose.layer_map(from, None, &mut self.worlds, doc, d)?;
                let target = pose.layer_map(index, Some(values), &mut self.worlds, doc, d)?;
                let key = (layer.pose.as_str(), layer.from_ms, d.part.as_str(), d.beat);
                if maps.insert(key, (source, target)).is_some() {
                    return Err("ambiguous drawing registration".into());
                }
            }
            outputs.push(sheet.proposal(
                values,
                doc,
                &|id, time| self.projection(&frame.points, id, time),
                &|id, time, d| {
                    maps.get(&(id, time, d.part.as_str(), d.beat))
                        .cloned()
                        .ok_or_else(|| "missing registered drawing transform".into())
                },
            )?);
        }
        Ok(outputs)
    }
}
