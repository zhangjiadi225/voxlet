//! Store each sampled corrective relative to the same rest shape. At runtime only
//! the two bracketing parameter samples contribute, but *all* count against the file limit.
use super::{sampling::Plan, Anchor, Deformation};
use crate::guard::Mutation;
use crate::shape_math::source::{unlocked, Point, Target};
use std::collections::BTreeMap;
use voxlet_compiler::{
    entity::{Change, Document, DriverInputSpec, DriverSpec, DriverTargetSpec, Edit, Lock},
    pipelines::surface::{
        MorphPointAddress, MorphPointDelta, MorphTargetSpec, Shape, SurfaceModel,
    },
};
use voxlet_format::{
    RigDriverCombine, RigDriverSample, RigDriverSampleValue, RigDriverScope, VoxletLimits,
};

/// Charge the borrowed names before cloning them for each retained address.
fn reserve_address(
    remaining: &mut usize,
    patch: &str,
    point_id: &str,
    delta_bytes: usize,
) -> Result<MorphPointAddress, String> {
    let bytes = patch
        .len()
        .saturating_add(point_id.len())
        .saturating_add(delta_bytes);
    crate::shape_math::charge_edit_bytes(remaining, bytes)?;
    Ok(MorphPointAddress::Named {
        patch: patch.to_owned(),
        point_id: point_id.to_owned(),
    })
}

pub(super) struct Proposal<'a> {
    target: &'a Target,
    model: &'a SurfaceModel,
    specs: Vec<(String, MorphTargetSpec)>,
    drivers: Vec<Edit>,
    limits: VoxletLimits,
    remaining_deltas: usize,
    remaining_bytes: &'a mut usize,
    target_slots: usize,
    driver_slots: usize,
    used: BTreeMap<(&'a str, &'a str), usize>,
}

impl<'a> Proposal<'a> {
    pub fn new(
        input: &'a Deformation,
        doc: &Document,
        model: &'a SurfaceModel,
        plan: &Plan<'_>,
        revision: &str,
        prior: &'a [Mutation],
        remaining_bytes: &'a mut usize,
    ) -> Result<Option<Self>, String> {
        let target = &input.target;
        let limits = VoxletLimits::default();
        let mut drivers = Vec::new();
        let n = plan.knots.len() - 1;
        let binding = input.binding.as_ref();
        let same_rep = || {
            prior
                .iter()
                .filter(move |m| m.rep == target.rep)
                .flat_map(|m| m.ops.iter())
        };
        let Some(name) = &input.name else {
            return Ok(None);
        };
        if name.trim().is_empty() {
            return Err("missing morph target name".into());
        }
        unlocked(doc, &target.part, Lock::Shape)?;
        let mut driver_slots = limits.max_drivers_per_rig;
        if binding.is_some() {
            unlocked(doc, &target.part, Lock::Motion)?;
            let active = doc
                .drivers
                .values()
                .filter(|d| d.rep.as_ref().is_none_or(|r| r == &target.rep))
                .count();
            let staged = same_rep()
                .filter(|edit| matches!(&edit.change, Change::UpsertDriver { .. }))
                .count();
            driver_slots = driver_slots.saturating_sub(active + staged);
        }
        // The file budget spans every part of this representation. Target
        // counts and per-point occupancy belong to a single surface table.
        let mut remaining_deltas = limits.max_morph_total_deltas;
        let mut used = BTreeMap::new();
        let mut generated = BTreeMap::new();
        let mut declared = 0;
        let pending = same_rep().filter_map(|edit| match &edit.change {
            Change::UpsertMorphTarget { spec, .. } => Some(spec),
            _ => None,
        });
        for spec in model.morph_targets.values().chain(pending) {
            remaining_deltas = remaining_deltas
                .checked_sub(spec.deltas.len())
                .ok_or("combined morph delta budget exceeded")?;
            if spec.part != target.part {
                continue;
            }
            declared += 1;
            for delta in &spec.deltas {
                match &delta.address {
                    MorphPointAddress::Named { patch, point_id } => {
                        *used.entry((patch.as_str(), point_id.as_str())).or_insert(0) += 1;
                    }
                    MorphPointAddress::Generated { patch, section, uv }
                        if uv.map(f32::to_bits) == [0; 2] =>
                    {
                        *generated
                            .entry((patch.as_str(), *section))
                            .or_insert(0usize) += 1;
                    }
                    _ => {}
                }
            }
        }
        // The compiler also indexes point clouds by the original section and
        // +0 UV bits. A legacy generated address consumes the same packed slot.
        if !generated.is_empty() {
            for (patch, layer) in &model.nodes[&target.part].patches {
                if let Shape::Points { points } = &layer.shape {
                    for (i, id) in points.keys().enumerate() {
                        if let Some(&count) = generated.get(&(patch.as_str(), i as u32)) {
                            *used.entry((patch.as_str(), id.as_str())).or_insert(0) += count;
                        }
                    }
                }
            }
        }
        let target_slots = limits.max_morph_targets.saturating_sub(declared);
        let mut specs = Vec::with_capacity(n);
        for i in 1..=n {
            let id = if n == 1 {
                name.clone()
            } else {
                format!("{name}.{i}")
            };
            if model.morph_targets.contains_key(&id) {
                return Err(format!("{id}: choose an unused morph target name"));
            }
            if let Some(b) = binding {
                let driver_id = format!("{}.{}.weight", target.rep, id);
                if doc.drivers.contains_key(&driver_id) {
                    return Err(format!("{driver_id}: driver already exists"));
                }
                let mut samples = Vec::with_capacity(n + 1);
                for (j, knot) in plan.knots.iter().enumerate() {
                    samples.push(RigDriverSample {
                        input: knot.parameter,
                        value: RigDriverSampleValue::Scalar {
                            value: if i == j { 1. } else { 0. },
                        },
                    });
                }
                if plan.knots[0].parameter > b.end {
                    samples.reverse();
                }
                let spec = DriverSpec {
                    scope: RigDriverScope::ActorShared,
                    rep: Some(target.rep.clone()),
                    input: DriverInputSpec::Param {
                        param: b.param.clone(),
                    },
                    target: DriverTargetSpec::MorphWeight {
                        part: target.part.clone(),
                        target: id.clone(),
                    },
                    combine: RigDriverCombine::Exclusive,
                    samples,
                };
                drivers.push(Edit {
                    part: target.part.clone(),
                    change: Change::UpsertDriver { driver_id, spec },
                });
            }
            specs.push((
                id,
                MorphTargetSpec {
                    base_geometry_revision: revision.to_string(),
                    part: target.part.clone(),
                    deltas: vec![],
                    critical_points: vec![],
                },
            ));
        }
        Ok(Some(Self {
            target,
            model,
            specs,
            drivers,
            limits,
            remaining_deltas,
            remaining_bytes,
            target_slots,
            driver_slots,
            used,
        }))
    }

    pub fn add(&mut self, k: usize, point: &Point<'a>, next: &Point<'_>) -> Result<(), String> {
        let pos = (next.p - point.p).as_vec3();
        let normal = (next.n - point.n).as_vec3();
        let radius = (next.radius - point.radius) as f32;
        if !pos.length_squared().is_finite() || !radius.is_finite() || !normal.is_finite() {
            return Err(format!(
                "{}: offset exceeds the representable range",
                point.id
            ));
        }
        // Skip exact identity and normal/area round-off from renormalizing unchanged unit vectors.
        if pos == glam::Vec3::ZERO
            && normal.length_squared() < 1e-24
            && (radius as f64).abs() < point.radius * 1e-12
        {
            return Ok(());
        }
        let used = self.used.entry((point.patch, point.id)).or_default();
        *used += 1;
        if *used > self.limits.max_morph_deltas_per_surfel {
            return Err(format!("{}: static per-point morph budget exceeded, reduce segments or separate the influence region",point.id));
        }
        self.remaining_deltas = self
            .remaining_deltas
            .checked_sub(1)
            .ok_or("morph delta budget exceeded")?;
        // Each emitted delta owns a position, a normal and a radius (seven f32s).
        let address = reserve_address(self.remaining_bytes, point.patch, point.id, 7 * 4)?;
        self.specs[k].1.deltas.push(MorphPointDelta {
            address,
            pos_delta: pos.to_array(),
            normal_delta: Some(normal.to_array()),
            radius_delta: radius,
        });
        Ok(())
    }

    pub fn finish(self, anchors: &[Anchor<'_>]) -> Result<(Mutation, usize), String> {
        let mut ops = vec![];
        let mut count = 0;
        let mut all_drivers = self.drivers.into_iter();
        let mut drivers = Vec::new();
        for (name, mut spec) in self.specs {
            let driver = all_drivers.next();
            // A trajectory may legitimately return to rest. Retained drivers
            // still have an explicit zero at every omitted knot.
            if spec.deltas.is_empty() {
                continue;
            }
            // Unmoved witnesses still matter for any retained target.
            for anchor in anchors {
                spec.critical_points.push(reserve_address(
                    self.remaining_bytes,
                    anchor.patch,
                    anchor.id,
                    0,
                )?);
            }
            if let Some(driver) = driver {
                drivers.push(driver);
            }
            spec.validate(self.model, &name)?;
            count += spec.deltas.len();
            ops.push(Edit {
                part: self.target.part.clone(),
                change: Change::UpsertMorphTarget { name, spec },
            });
        }
        if ops.is_empty() {
            return Err("empty corrective, no edit proposed".into());
        }
        if ops.len() > self.target_slots {
            return Err("target budget exceeded".into());
        }
        if drivers.len() > self.driver_slots {
            return Err("driver budget exceeded".into());
        }
        ops.extend(drivers);
        Ok((
            Mutation {
                rep: self.target.rep.clone(),
                ops,
            },
            count,
        ))
    }
}
