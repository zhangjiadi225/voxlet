//! Coordination for guarded static rest-pose continuous local flow and surface adaptation across 2D drawing and 3D surface domains.
pub(super) mod coordinate;
mod drawing;
mod protect;
mod surface;

use crate::{
    guard::Mutation,
    identity::{
        Bindings, DrawingFlow, Group, NamedTarget, Selection, SurfaceAdapt, SurfaceFlow, Table,
    },
    shape_math::form::FormTrace,
};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use voxlet_compiler::entity::{Document, Lock, REST};

pub(super) type Plan = (Vec<Mutation>, Vec<FormTrace>, usize, usize, Value);

#[derive(Clone, Copy)]
enum Mode<'a> {
    Flow(Option<&'a SurfaceFlow>),
    Adapt(&'a SurfaceAdapt),
}

impl Mode<'_> {
    fn kind(self) -> &'static str {
        match self {
            Self::Flow(_) => "flow",
            Self::Adapt(_) => "adapt",
        }
    }

    fn has_surface(self) -> bool {
        matches!(self, Self::Flow(Some(_)) | Self::Adapt(_))
    }

    fn validate_surface(self) -> Result<(), String> {
        match self {
            Self::Flow(Some(control)) => validate_surface(control),
            Self::Flow(None) => Ok(()),
            Self::Adapt(control) => validate_surface_adapt(control),
        }
    }

    fn plan_surface(
        self,
        doc: &Document,
        table: &Table,
        group: &Group,
        protected: &BTreeMap<String, BTreeSet<String>>,
    ) -> Result<Option<(Mutation, usize, Value)>, String> {
        match self {
            Self::Flow(Some(control)) => {
                surface::plan(doc, table, group, control, protected).map(Some)
            }
            Self::Flow(None) => Ok(None),
            Self::Adapt(control) => {
                surface::adapt::plan(doc, table, group, control, protected).map(Some)
            }
        }
    }
}

/// Plan a static rest-pose continuous local flow edit for one confirmed identity group.
/// Callers validate exact confirmed binding pins, non-empty controls, and cross-slot aliases before invoking this coordinator.
pub(super) fn plan(
    doc: &Document,
    bindings: &Bindings,
    target: &NamedTarget,
    table: &Table,
    selected: &Selection,
    drawing: Option<&DrawingFlow>,
    surface: Option<&SurfaceFlow>,
) -> Result<Plan, String> {
    plan_with(
        doc,
        bindings,
        target,
        table,
        selected,
        drawing,
        Mode::Flow(surface),
    )
}

/// Plan a static rest-pose surface adaptation with optional 2D drawing flow for one confirmed identity group.
/// Callers validate exact confirmed binding pins, non-empty controls, and cross-slot aliases before invoking this coordinator.
pub(super) fn plan_adapt(
    doc: &Document,
    bindings: &Bindings,
    target: &NamedTarget,
    table: &Table,
    selected: &Selection,
    drawing: Option<&DrawingFlow>,
    surface: &SurfaceAdapt,
) -> Result<Plan, String> {
    plan_with(
        doc,
        bindings,
        target,
        table,
        selected,
        drawing,
        Mode::Adapt(surface),
    )
}

fn plan_with(
    doc: &Document,
    bindings: &Bindings,
    target: &NamedTarget,
    table: &Table,
    selected: &Selection,
    drawing: Option<&DrawingFlow>,
    mode: Mode<'_>,
) -> Result<Plan, String> {
    if table.action != REST || table.beat != 0 {
        return Err(format!(
            "identity {} requires static {REST} beat 0",
            mode.kind()
        ));
    }
    let part = doc.parts.get(&table.part).ok_or("unknown part")?;
    for field in [Lock::Shape, Lock::Color] {
        if part.locked.contains(&field) {
            return Err(format!("{}: locked {field:?}", table.part));
        }
    }

    if let Some(control) = drawing {
        validate_drawing(control)?;
    }
    mode.validate_surface()?;

    let protected = protect::collect(
        doc,
        bindings,
        target,
        table,
        (drawing.is_some(), mode.has_surface()),
    )?;

    let mut changes = Vec::new();
    let mut traces = Vec::new();
    let mut changed_cells = 0;
    let mut changed_particles = 0;
    let mut stats = Map::new();

    // Drawing mutation must sit at ordinal 0 to match its FormTrace provenance.
    if let Some(control) = drawing {
        let (mutation, trace, changed, drawing_stats) =
            drawing::plan(doc, table, &selected.group, control, &protected.cells)?;
        changes.push(mutation);
        traces.push(trace);
        changed_cells = changed;
        stats.insert("drawing".into(), drawing_stats);
    }

    if let Some((mutation, changed, surface_stats)) =
        mode.plan_surface(doc, table, &selected.group, &protected.particles)?
    {
        changes.push(mutation);
        changed_particles = changed;
        stats.insert("surface".into(), surface_stats);
    }

    Ok((
        changes,
        traces,
        changed_cells,
        changed_particles,
        Value::Object(stats),
    ))
}

/// Smooth C1 cubic falloff in `[0, 1]` over `[0, radius]`.
pub(super) fn weight(distance: f64, radius: f64) -> f64 {
    if !distance.is_finite() || !radius.is_finite() || radius <= 0.0 {
        return 0.0;
    }
    let t = (1.0 - distance / radius).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn validate_drawing(control: &DrawingFlow) -> Result<(), String> {
    if control.radius == 0 {
        return Err("drawing flow radius must be positive".into());
    }
    if control.delta == [0, 0] {
        return Err("drawing flow delta must be nonzero".into());
    }
    Ok(())
}

fn validate_surface_controls(
    kind: &str,
    delta: [f32; 3],
    radius: f32,
    spacing: f32,
    require_nonzero_delta: bool,
) -> Result<(), String> {
    if !delta.iter().all(|v| v.is_finite()) {
        return Err(format!("surface {kind} requires finite delta"));
    }
    if require_nonzero_delta && delta.iter().all(|&v| v == 0.0) {
        return Err(format!("surface {kind} delta must be nonzero"));
    }
    if !radius.is_finite() || radius <= 0.0 {
        return Err(format!("surface {kind} radius must be finite and positive"));
    }
    if !spacing.is_finite() || spacing <= 0.0 {
        return Err(format!(
            "surface {kind} spacing must be finite and positive"
        ));
    }
    Ok(())
}

fn validate_surface(control: &SurfaceFlow) -> Result<(), String> {
    validate_surface_controls("flow", control.delta, control.radius, control.spacing, true)
}

fn validate_surface_adapt(control: &SurfaceAdapt) -> Result<(), String> {
    validate_surface_controls(
        "adapt",
        control.delta,
        control.radius,
        control.spacing,
        false,
    )?;
    if !(1..=6).contains(&control.passes) {
        return Err("surface adapt passes must be in 1..=6".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{validate_surface_adapt, weight};
    use crate::identity::SurfaceAdapt;

    #[test]
    fn weight_is_c1_monotone_and_bounded() {
        let radius = 4.0;
        assert_eq!(weight(-1.0, radius), 1.0);
        assert_eq!(weight(0.0, radius), 1.0);
        assert_eq!(weight(2.0, radius), 0.5);
        assert_eq!(weight(radius, radius), 0.0);
        assert_eq!(weight(6.0, radius), 0.0);
        assert_eq!(weight(1.0, 0.0), 0.0);
        assert_eq!(weight(f64::NAN, radius), 0.0);

        let steps = 64;
        let mut prev = weight(0.0, radius);
        for i in 1..=steps {
            let d = radius * (i as f64) / (steps as f64);
            let w = weight(d, radius);
            assert!((0.0..=1.0).contains(&w));
            assert!(w < prev, "expected strictly decreasing weight at d={d}");
            prev = w;
        }

        // Verify zero slope at both boundaries (C1 continuity).
        let eps = 1e-5;
        let start_slope = (weight(0.0, radius) - weight(eps, radius)) / eps;
        let end_slope = (weight(radius - eps, radius) - weight(radius, radius)) / eps;
        assert!(
            start_slope.abs() < 1e-4,
            "nonzero start slope: {start_slope}"
        );
        assert!(end_slope.abs() < 1e-4, "nonzero end slope: {end_slope}");
    }

    #[test]
    fn validate_surface_adapt_accepts_zero_delta_and_bounds_controls() {
        let make = |radius, spacing, passes, delta| SurfaceAdapt {
            radius,
            spacing,
            passes,
            repair_gaps: false,
            delta,
        };
        assert!(validate_surface_adapt(&make(4.0, 1.0, 1, [0.0, 0.0, 0.0])).is_ok());
        assert!(validate_surface_adapt(&make(4.0, 1.0, 6, [0.0, 0.0, 0.0])).is_ok());

        assert!(validate_surface_adapt(&make(4.0, 1.0, 0, [0.0, 0.0, 0.0])).is_err());
        assert!(validate_surface_adapt(&make(4.0, 1.0, 7, [0.0, 0.0, 0.0])).is_err());
        assert!(validate_surface_adapt(&make(0.0, 1.0, 3, [0.0, 0.0, 0.0])).is_err());
        assert!(validate_surface_adapt(&make(f32::NAN, 1.0, 3, [0.0, 0.0, 0.0])).is_err());
        assert!(validate_surface_adapt(&make(4.0, -1.0, 3, [0.0, 0.0, 0.0])).is_err());
        assert!(validate_surface_adapt(&make(4.0, f32::INFINITY, 3, [0.0, 0.0, 0.0])).is_err());
        assert!(validate_surface_adapt(&make(4.0, 1.0, 3, [f32::NAN, 0.0, 0.0])).is_err());
    }
}
