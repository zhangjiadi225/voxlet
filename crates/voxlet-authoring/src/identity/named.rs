//! Named identity catalog discovery and guarded exact-target edit planning.
mod relay;

use super::{Bindings, Group, Links, Selection, Table};
use crate::{guard::Mutation, playback::Particle, shape_math::form::FormTrace};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use voxlet_compiler::entity::{Compilation, Document};

pub(crate) type PlannedEdit = (Vec<Mutation>, Value, Vec<FormTrace>);

/// Exact reference to one confirmed binding slot and one group inside it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NamedTarget {
    pub name: String,
    pub group: String,
}

// Reject explicit JSON `null` for optional control objects while still allowing omission.
fn present<'de, T, D>(deserializer: D) -> Result<Option<T>, D::Error>
where
    T: Deserialize<'de>,
    D: Deserializer<'de>,
{
    T::deserialize(deserializer).map(Some)
}

/// Explicit 2D canvas-space translation and linear horizontal shear on a named group.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DrawingDeform {
    /// Canvas-space `[dx, dy]` translation in pixel cells.
    pub delta: [i32; 2],
    /// Total horizontal shear in pixel cells applied linearly from top to bottom of the group.
    #[serde(default)]
    pub shear_x: i32,
}

/// Explicit 3D patch-local translation and linear horizontal shear on a named group.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SurfaceDeform {
    pub delta: [f32; 3],
    #[serde(default)]
    pub shear_x: f32,
}

/// Explicit 2D canvas-space continuous local warp on a named group.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DrawingFlow {
    /// Canvas-space `[dx, dy]` translation in pixel cells.
    pub delta: [i32; 2],
    /// Falloff radius in pixel cells for surrounding unbound ink.
    pub radius: u16,
}

/// Explicit 3D patch-local continuous warp and edge refinement on a named group.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SurfaceFlow {
    pub delta: [f32; 3],
    pub radius: f32,
    pub spacing: f32,
}

// Default relative link-length strain limit for coordinated surface deformation.
fn default_coordinate_max_strain() -> f32 {
    0.5
}

/// Explicit 3D patch-local continuous warp and strain-checked edge refinement across coordinated groups.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CoordinateSurface {
    pub delta: [f32; 3],
    pub radius: f32,
    pub spacing: f32,
    #[serde(default = "default_coordinate_max_strain")]
    pub max_strain: f32,
}

// Planning exits on the first stable pass; explicit smaller limits are for bounded previews.
fn default_adapt_passes() -> u8 {
    6
}

/// Explicit 3D patch-local adaptive topology refinement with optional transport on a named group.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SurfaceAdapt {
    pub radius: f32,
    pub spacing: f32,
    #[serde(default = "default_adapt_passes")]
    pub passes: u8,
    #[serde(default)]
    pub repair_gaps: bool,
    #[serde(default)]
    pub delta: [f32; 3],
}

/// Supported high-level edits on a confirmed named identity target.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum NamedEdit {
    Paint {
        rgb: [u8; 3],
    },
    Deform {
        #[serde(
            default,
            deserialize_with = "present",
            skip_serializing_if = "Option::is_none"
        )]
        drawing: Option<DrawingDeform>,
        #[serde(
            default,
            deserialize_with = "present",
            skip_serializing_if = "Option::is_none"
        )]
        surface: Option<SurfaceDeform>,
    },
    Flow {
        #[serde(
            default,
            deserialize_with = "present",
            skip_serializing_if = "Option::is_none"
        )]
        drawing: Option<DrawingFlow>,
        #[serde(
            default,
            deserialize_with = "present",
            skip_serializing_if = "Option::is_none"
        )]
        surface: Option<SurfaceFlow>,
    },
    Adapt {
        surface: SurfaceAdapt,
        #[serde(
            default,
            deserialize_with = "present",
            skip_serializing_if = "Option::is_none"
        )]
        drawing: Option<DrawingFlow>,
    },
    Coordinate {
        members: Vec<NamedTarget>,
        #[serde(
            default,
            deserialize_with = "present",
            skip_serializing_if = "Option::is_none"
        )]
        drawing: Option<DrawingFlow>,
        #[serde(
            default,
            deserialize_with = "present",
            skip_serializing_if = "Option::is_none"
        )]
        surface: Option<CoordinateSurface>,
    },
    Relay {
        members: Vec<NamedTarget>,
        rgb: [u8; 3],
    },
}

/// Structural catalog listing from accepted bindings only, without loading source blocks or products.
pub(crate) fn catalog(
    entity_id: &str,
    revision: &str,
    bindings: Option<&Bindings>,
) -> Result<Value, String> {
    let Some(bindings) = bindings else {
        return Ok(catalog_response(
            entity_id,
            revision,
            None,
            Vec::new(),
            json!({}),
        ));
    };
    bindings.check(entity_id, revision)?;
    let identity_id = bindings.id()?;
    let mut targets = Vec::new();
    for (name, table) in &bindings.tables {
        let Links::Groups { groups } = &table.links else {
            return Err("persisted identity tables must use explicit groups".into());
        };
        for group in groups {
            targets.push(describe_target(name, table, group));
        }
    }
    Ok(catalog_response(
        entity_id,
        revision,
        Some(&identity_id),
        targets,
        json!(&bindings.pending),
    ))
}

/// Focused single-target inspection that also reads current 2D and 3D source appearance.
pub(crate) fn inspect_target(
    doc: &Document,
    build: &Compilation,
    bindings: Option<&Bindings>,
    target: &NamedTarget,
) -> Result<Value, String> {
    super::bindings::check_build(doc, build)?;
    let revision = build.revision();
    let bindings = bindings.ok_or("no accepted identity bindings exist for this revision")?;
    bindings.check(&doc.entity_id, revision)?;
    let identity_id = bindings.id()?;
    let (table, selected) = resolve_target(doc, build, bindings, target)?;
    let mut response = catalog_response(
        &doc.entity_id,
        revision,
        Some(&identity_id),
        vec![describe_target(&target.name, table, &selected.group)],
        json!(&bindings.pending),
    );
    response["appearance"] = json!({
        "source_frame": selected.source_frame,
        "pixel_rgb": uniform_rgb(selected.rgba.iter().map(|c| [c[0], c[1], c[2]])),
        "surface_rgb": uniform_rgb(selected.materials.iter().map(|m| m.rgb)),
    });
    response["partition"] =
        super::impact::partition_info(doc, bindings, target, table, &selected.group);
    Ok(response)
}

pub(crate) fn plan_edit(
    doc: &Document,
    build: &Compilation,
    bindings: Option<&Bindings>,
    identity_id: &str,
    target: &NamedTarget,
    edit: &NamedEdit,
) -> Result<PlannedEdit, String> {
    let (bindings, actual_id) = check_pin(doc, build, bindings, identity_id)?;

    let (table, selected) = resolve_target(doc, build, bindings, target)?;
    let (changes, traces, changed_cells, changed_particles, also_affected, domain_summary) =
        match edit {
            NamedEdit::Paint { rgb } => {
                let rgb = *rgb;
                let changes = super::paint(table, &selected, rgb)?;
                let changed_cells = selected.rgba.iter().filter(|c| c[..3] != rgb).count();
                let changed_particles = selected.materials.iter().filter(|m| m.rgb != rgb).count();
                let also_affected =
                    super::impact::also_affected(doc, bindings, target, table, &selected, rgb);
                (
                    changes,
                    Vec::new(),
                    changed_cells,
                    changed_particles,
                    also_affected,
                    None,
                )
            }
            NamedEdit::Deform { drawing, surface } => {
                check_domain_edit(
                    "deform",
                    (drawing.is_some(), surface.is_some()),
                    doc,
                    bindings,
                    target,
                    table,
                    &selected.group,
                )?;
                let (changes, traces, changed_cells, changed_particles) =
                    super::deform::plan(doc, table, &selected, drawing.as_ref(), surface.as_ref())?;
                (
                    changes,
                    traces,
                    changed_cells,
                    changed_particles,
                    Vec::new(),
                    None,
                )
            }
            NamedEdit::Flow { drawing, surface } => {
                check_domain_edit(
                    "flow",
                    (drawing.is_some(), surface.is_some()),
                    doc,
                    bindings,
                    target,
                    table,
                    &selected.group,
                )?;
                let (changes, traces, changed_cells, changed_particles, flow) = super::flow::plan(
                    doc,
                    bindings,
                    target,
                    table,
                    &selected,
                    drawing.as_ref(),
                    surface.as_ref(),
                )?;
                (
                    changes,
                    traces,
                    changed_cells,
                    changed_particles,
                    Vec::new(),
                    Some(("flow", flow)),
                )
            }
            NamedEdit::Adapt { surface, drawing } => {
                check_domain_edit(
                    "adapt",
                    (drawing.is_some(), true),
                    doc,
                    bindings,
                    target,
                    table,
                    &selected.group,
                )?;
                let (changes, traces, changed_cells, changed_particles, adapt) =
                    super::flow::plan_adapt(
                        doc,
                        bindings,
                        target,
                        table,
                        &selected,
                        drawing.as_ref(),
                        surface,
                    )?;
                (
                    changes,
                    traces,
                    changed_cells,
                    changed_particles,
                    Vec::new(),
                    Some(("adapt", adapt)),
                )
            }
            NamedEdit::Coordinate {
                members,
                drawing,
                surface,
            } => {
                let (changes, traces, changed_cells, changed_particles, coordinate) =
                    super::flow::coordinate::plan(
                        doc,
                        build,
                        bindings,
                        target,
                        table,
                        &selected,
                        members,
                        drawing.as_ref(),
                        surface.as_ref(),
                    )?;
                (
                    changes,
                    traces,
                    changed_cells,
                    changed_particles,
                    members.clone(),
                    Some(("coordinate", coordinate)),
                )
            }
            NamedEdit::Relay { members, rgb } => {
                let (changes, changed_cells, changed_particles, relay_stats) = relay::plan(
                    doc, build, bindings, target, table, &selected, members, *rgb,
                )?;
                (
                    changes,
                    Vec::new(),
                    changed_cells,
                    changed_particles,
                    members.clone(),
                    Some(("relay", relay_stats)),
                )
            }
        };

    let surface_scope =
        if changed_particles > 0 || changes.iter().any(|change| change.rep == table.surface) {
            "shared"
        } else {
            "unchanged"
        };
    let mut summary = describe_target(&target.name, table, &selected.group);
    summary["edit"] = json!(edit);
    summary["identity_id"] = json!(actual_id);
    summary["source_frame"] = json!(selected.source_frame);
    summary["changed_cells"] = json!(changed_cells);
    summary["changed_particles"] = json!(changed_particles);
    summary["surface_scope"] = json!(surface_scope);
    summary["also_affected"] = json!(also_affected);
    if let Some((key, stats)) = domain_summary {
        summary[key] = stats;
    }
    Ok((changes, summary, traces))
}

pub(super) fn check_domain_edit(
    kind: &str,
    domains: (bool, bool),
    doc: &Document,
    bindings: &Bindings,
    target: &NamedTarget,
    table: &Table,
    group: &Group,
) -> Result<(), String> {
    let (has_drawing, has_surface) = domains;
    if !has_drawing && !has_surface {
        return Err(format!(
            "{kind} edit requires at least one of drawing or surface"
        ));
    }
    let (drawing_aliases, surface_aliases) =
        super::impact::aliases(doc, bindings, target, table, group);
    if has_drawing && !drawing_aliases.is_empty() {
        return Err(format!(
            "cannot {kind} drawing: target aliases another confirmed binding ({})",
            format_aliases(&drawing_aliases)
        ));
    }
    if has_surface && !surface_aliases.is_empty() {
        return Err(format!(
            "cannot {kind} surface: target aliases another confirmed binding ({})",
            format_aliases(&surface_aliases)
        ));
    }
    Ok(())
}

pub(super) fn check_pin<'a>(
    doc: &Document,
    build: &Compilation,
    bindings: Option<&'a Bindings>,
    identity_id: &str,
) -> Result<(&'a Bindings, String), String> {
    super::bindings::check_build(doc, build)?;
    if identity_id.trim().is_empty() {
        return Err("identity_id must not be blank".into());
    }
    let bindings = bindings.ok_or("no accepted identity bindings exist for this revision")?;
    bindings.check(&doc.entity_id, build.revision())?;
    // Reject stale binding pins before reading source cells or surface products.
    let actual_id = bindings.id()?;
    if actual_id != identity_id {
        return Err("stale or mismatched identity_id".into());
    }
    Ok((bindings, actual_id))
}

pub(super) fn lookup_group<'a>(
    bindings: &'a Bindings,
    target: &NamedTarget,
) -> Result<(&'a Table, usize), String> {
    let Some(table) = bindings.tables.get(&target.name) else {
        if let Some(reasons) = bindings.pending.get(&target.name) {
            return Err(format!(
                "identity binding {} is pending confirmation: {}",
                target.name,
                reasons.join("; ")
            ));
        }
        return Err(format!("unknown identity binding {}", target.name));
    };
    let Links::Groups { groups } = &table.links else {
        return Err("persisted identity tables must use explicit groups".into());
    };
    let index = groups
        .iter()
        .position(|group| group.id == target.group)
        .ok_or_else(|| {
            format!(
                "unknown identity group {} in binding {}",
                target.group, target.name
            )
        })?;
    Ok((table, index))
}

pub(super) fn resolve_target<'a>(
    doc: &Document,
    build: &Compilation,
    bindings: &'a Bindings,
    target: &NamedTarget,
) -> Result<(&'a Table, Selection), String> {
    let (table, index) = lookup_group(bindings, target)?;
    let Links::Groups { groups } = &table.links else {
        return Err("persisted identity tables must use explicit groups".into());
    };
    let selected = super::select_group(table, groups[index].clone(), doc, |rep| {
        build
            .product(rep)
            .ok_or_else(|| "missing surface product".to_string())
    })?;
    Ok((table, selected))
}

fn catalog_response(
    entity_id: &str,
    revision: &str,
    identity_id: Option<&str>,
    targets: Vec<Value>,
    pending: Value,
) -> Value {
    json!({
        "entity_id": entity_id,
        "revision": revision,
        "identity_id": identity_id,
        "targets": targets,
        "pending": pending,
    })
}

fn describe_target(name: &str, table: &Table, group: &Group) -> Value {
    json!({
        "target": { "name": name, "group": group.id },
        "part": table.part, "pixels": table.pixels, "surface": table.surface,
        "action": table.action, "beat": table.beat,
        "cell_count": group.cells.len(), "particle_count": group.particles.len(),
    })
}

fn uniform_rgb(mut colors: impl Iterator<Item = [u8; 3]>) -> Option<[u8; 3]> {
    let first = colors.next()?;
    colors.all(|rgb| rgb == first).then_some(first)
}

pub(super) fn format_aliases(aliases: &[NamedTarget]) -> String {
    aliases
        .iter()
        .map(|alias| format!("{}/{}", alias.name, alias.group))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Build a reusable exact-set matcher over signed-zero-normalized particle addresses.
pub(super) fn same_particle_set<'a>(
    expected: &'a [Particle],
) -> impl Fn(&'a [Particle]) -> bool + 'a {
    let expected: BTreeSet<_> = expected
        .iter()
        .map(super::migration::particle_address)
        .collect();
    move |actual: &'a [Particle]| {
        if actual.len() != expected.len() {
            return false;
        }
        let actual: BTreeSet<_> = actual
            .iter()
            .map(super::migration::particle_address)
            .collect();
        actual == expected
    }
}

#[cfg(test)]
mod tests {
    use super::{
        CoordinateSurface, DrawingDeform, DrawingFlow, NamedEdit, NamedTarget, SurfaceAdapt,
        SurfaceDeform, SurfaceFlow,
    };
    use serde_json::{from_value, json, to_value};

    #[test]
    fn deform_rejects_explicit_null_and_allows_omitted_controls() {
        assert!(from_value::<NamedEdit>(json!({
            "kind": "deform",
            "drawing": { "delta": [1, 0] },
            "surface": null,
        }))
        .is_err());
        assert!(from_value::<NamedEdit>(json!({
            "kind": "deform",
            "drawing": null,
            "surface": { "delta": [0.25, 0.0, 0.0] },
        }))
        .is_err());

        let drawing_only: NamedEdit = from_value(json!({
            "kind": "deform",
            "drawing": { "delta": [2, -1], "shear_x": 1 },
        }))
        .expect("omitted surface should deserialize");
        assert_eq!(
            drawing_only,
            NamedEdit::Deform {
                drawing: Some(DrawingDeform {
                    delta: [2, -1],
                    shear_x: 1,
                }),
                surface: None,
            }
        );

        let surface_only: NamedEdit = from_value(json!({
            "kind": "deform",
            "surface": { "delta": [0.25, 0.0, -0.5] },
        }))
        .expect("omitted drawing should deserialize");
        assert_eq!(
            surface_only,
            NamedEdit::Deform {
                drawing: None,
                surface: Some(SurfaceDeform {
                    delta: [0.25, 0.0, -0.5],
                    shear_x: 0.0,
                }),
            }
        );
    }

    #[test]
    fn flow_rejects_null_unknown_and_missing_fields_and_roundtrips() {
        assert!(from_value::<NamedEdit>(json!({
            "kind": "flow",
            "drawing": { "delta": [1, 0], "radius": 3 },
            "surface": null,
        }))
        .is_err());
        assert!(from_value::<NamedEdit>(json!({
            "kind": "flow",
            "drawing": null,
            "surface": { "delta": [0.25, 0.0, 0.0], "radius": 0.5, "spacing": 0.1 },
        }))
        .is_err());
        assert!(from_value::<NamedEdit>(json!({
            "kind": "flow",
            "drawing": { "delta": [1, 0], "radius": 3, "extra": true },
        }))
        .is_err());
        assert!(from_value::<NamedEdit>(json!({
            "kind": "flow",
            "surface": { "delta": [0.25, 0.0, 0.0], "radius": 0.5, "spacing": 0.1, "extra": 1 },
        }))
        .is_err());
        assert!(from_value::<NamedEdit>(json!({
            "kind": "flow",
            "drawing": { "delta": [1, 0] },
        }))
        .is_err());
        assert!(from_value::<NamedEdit>(json!({
            "kind": "flow",
            "surface": { "delta": [0.25, 0.0, 0.0], "radius": 0.5 },
        }))
        .is_err());

        let drawing_only: NamedEdit = from_value(json!({
            "kind": "flow",
            "drawing": { "delta": [2, -1], "radius": 4 },
        }))
        .expect("drawing-only flow should deserialize");
        assert_eq!(
            drawing_only,
            NamedEdit::Flow {
                drawing: Some(DrawingFlow {
                    delta: [2, -1],
                    radius: 4,
                }),
                surface: None,
            }
        );
        assert_eq!(
            to_value(&drawing_only).expect("drawing-only flow should serialize"),
            json!({
                "kind": "flow",
                "drawing": { "delta": [2, -1], "radius": 4 },
            })
        );

        let both: NamedEdit = from_value(json!({
            "kind": "flow",
            "drawing": { "delta": [1, 0], "radius": 2 },
            "surface": { "delta": [0.25, 0.0, -0.5], "radius": 0.75, "spacing": 0.2 },
        }))
        .expect("combined flow should deserialize");
        assert_eq!(
            both,
            NamedEdit::Flow {
                drawing: Some(DrawingFlow {
                    delta: [1, 0],
                    radius: 2,
                }),
                surface: Some(SurfaceFlow {
                    delta: [0.25, 0.0, -0.5],
                    radius: 0.75,
                    spacing: 0.2,
                }),
            }
        );
    }

    #[test]
    fn adapt_defaults_roundtrip_and_rejects_null_unknown_and_missing_fields() {
        for invalid in [
            json!({ "kind": "adapt" }),
            json!({ "kind": "adapt", "surface": null }),
            json!({
                "kind": "adapt",
                "surface": { "radius": 4.0, "spacing": 1.0 },
                "drawing": null,
            }),
            json!({
                "kind": "adapt",
                "surface": { "radius": 4.0, "spacing": 1.0, "passes": null },
            }),
            json!({
                "kind": "adapt",
                "surface": { "radius": 4.0, "spacing": 1.0, "repair_gaps": null },
            }),
            json!({
                "kind": "adapt",
                "surface": { "radius": 4.0, "spacing": 1.0, "delta": null },
            }),
            json!({ "kind": "adapt", "surface": { "radius": 4.0 } }),
            json!({ "kind": "adapt", "surface": { "spacing": 1.0 } }),
            json!({
                "kind": "adapt",
                "surface": { "radius": 4.0, "spacing": 1.0, "extra": 1 },
            }),
            json!({
                "kind": "adapt",
                "surface": { "radius": 4.0, "spacing": 1.0 },
                "drawing": { "delta": [1, 0], "radius": 2, "extra": true },
            }),
            json!({
                "kind": "adapt",
                "surface": { "radius": 4.0, "spacing": 1.0 },
                "extra": true,
            }),
        ] {
            assert!(
                from_value::<NamedEdit>(invalid.clone()).is_err(),
                "expected invalid adapt edit to fail: {invalid}"
            );
        }

        let defaults: NamedEdit = from_value(json!({
            "kind": "adapt",
            "surface": { "radius": 4.0, "spacing": 1.0 },
        }))
        .expect("minimal adapt should apply defaults");
        assert_eq!(
            defaults,
            NamedEdit::Adapt {
                surface: SurfaceAdapt {
                    radius: 4.0,
                    spacing: 1.0,
                    passes: 6,
                    repair_gaps: false,
                    delta: [0.0, 0.0, 0.0],
                },
                drawing: None,
            }
        );
        assert_eq!(
            to_value(&defaults).expect("minimal adapt should serialize"),
            json!({
                "kind": "adapt",
                "surface": {
                    "radius": 4.0,
                    "spacing": 1.0,
                    "passes": 6,
                    "repair_gaps": false,
                    "delta": [0.0, 0.0, 0.0],
                },
            })
        );

        let full_json = json!({
            "kind": "adapt",
            "surface": {
                "radius": 3.5,
                "spacing": 0.5,
                "passes": 5,
                "repair_gaps": true,
                "delta": [0.25, -0.5, 1.0],
            },
            "drawing": { "delta": [2, -1], "radius": 4 },
        });
        let full: NamedEdit = from_value(full_json.clone()).expect("full adapt should deserialize");
        assert_eq!(
            full,
            NamedEdit::Adapt {
                surface: SurfaceAdapt {
                    radius: 3.5,
                    spacing: 0.5,
                    passes: 5,
                    repair_gaps: true,
                    delta: [0.25, -0.5, 1.0],
                },
                drawing: Some(DrawingFlow {
                    delta: [2, -1],
                    radius: 4,
                }),
            }
        );
        assert_eq!(
            to_value(&full).expect("full adapt should serialize"),
            full_json
        );
    }

    #[test]
    fn coordinate_defaults_roundtrip_and_rejects_null_unknown_and_missing_fields() {
        for invalid in [
            json!({
                "kind": "coordinate",
                "drawing": { "delta": [1, 0], "radius": 2 },
            }),
            json!({
                "kind": "coordinate",
                "members": null,
                "drawing": { "delta": [1, 0], "radius": 2 },
            }),
            json!({
                "kind": "coordinate",
                "members": [{ "name": "rest", "group": "right", "extra": 1 }],
                "drawing": { "delta": [1, 0], "radius": 2 },
            }),
            json!({
                "kind": "coordinate",
                "members": [{ "name": "rest", "group": "right" }],
                "drawing": null,
            }),
            json!({
                "kind": "coordinate",
                "members": [{ "name": "rest", "group": "right" }],
                "surface": null,
            }),
            json!({
                "kind": "coordinate",
                "members": [{ "name": "rest", "group": "right" }],
                "surface": { "delta": [0.25, 0.0, 0.0], "radius": 1.0, "spacing": 0.5, "max_strain": null },
            }),
            json!({
                "kind": "coordinate",
                "members": [{ "name": "rest", "group": "right" }],
                "surface": { "radius": 1.0, "spacing": 0.5 },
            }),
            json!({
                "kind": "coordinate",
                "members": [{ "name": "rest", "group": "right" }],
                "surface": { "delta": [0.25, 0.0, 0.0], "spacing": 0.5 },
            }),
            json!({
                "kind": "coordinate",
                "members": [{ "name": "rest", "group": "right" }],
                "surface": { "delta": [0.25, 0.0, 0.0], "radius": 1.0 },
            }),
            json!({
                "kind": "coordinate",
                "members": [{ "name": "rest", "group": "right" }],
                "surface": { "delta": [0.25, 0.0, 0.0], "radius": 1.0, "spacing": 0.5, "extra": 1 },
            }),
            json!({
                "kind": "coordinate",
                "members": [{ "name": "rest", "group": "right" }],
                "extra": true,
            }),
        ] {
            assert!(
                from_value::<NamedEdit>(invalid.clone()).is_err(),
                "expected invalid coordinate edit to fail: {invalid}"
            );
        }

        let defaults: NamedEdit = from_value(json!({
            "kind": "coordinate",
            "members": [{ "name": "rest", "group": "right" }],
            "surface": { "delta": [0.25, 0.0, -0.5], "radius": 1.5, "spacing": 0.5 },
        }))
        .expect("minimal coordinate surface should apply default max_strain");
        assert_eq!(
            defaults,
            NamedEdit::Coordinate {
                members: vec![NamedTarget {
                    name: "rest".into(),
                    group: "right".into(),
                }],
                drawing: None,
                surface: Some(CoordinateSurface {
                    delta: [0.25, 0.0, -0.5],
                    radius: 1.5,
                    spacing: 0.5,
                    max_strain: 0.5,
                }),
            }
        );
        assert_eq!(
            to_value(&defaults).expect("minimal coordinate should serialize"),
            json!({
                "kind": "coordinate",
                "members": [{ "name": "rest", "group": "right" }],
                "surface": {
                    "delta": [0.25, 0.0, -0.5],
                    "radius": 1.5,
                    "spacing": 0.5,
                    "max_strain": 0.5,
                },
            })
        );

        let full_json = json!({
            "kind": "coordinate",
            "members": [{ "name": "rest", "group": "right" }],
            "drawing": { "delta": [2, -1], "radius": 4 },
            "surface": {
                "delta": [0.25, -0.5, 1.0],
                "radius": 3.5,
                "spacing": 0.5,
                "max_strain": 0.25,
            },
        });
        let full: NamedEdit =
            from_value(full_json.clone()).expect("full coordinate should deserialize");
        assert_eq!(
            full,
            NamedEdit::Coordinate {
                members: vec![NamedTarget {
                    name: "rest".into(),
                    group: "right".into(),
                }],
                drawing: Some(DrawingFlow {
                    delta: [2, -1],
                    radius: 4,
                }),
                surface: Some(CoordinateSurface {
                    delta: [0.25, -0.5, 1.0],
                    radius: 3.5,
                    spacing: 0.5,
                    max_strain: 0.25,
                }),
            }
        );
        assert_eq!(
            to_value(&full).expect("full coordinate should serialize"),
            full_json
        );
    }

    #[test]
    fn relay_roundtrip_and_rejects_null_unknown_and_missing_fields() {
        for invalid in [
            json!({ "kind": "relay", "rgb": [10, 20, 30] }),
            json!({ "kind": "relay", "members": [{ "name": "walk", "group": "body" }] }),
            json!({ "kind": "relay", "members": null, "rgb": [10, 20, 30] }),
            json!({ "kind": "relay", "members": [{ "name": "walk", "group": "body" }], "rgb": null }),
            json!({
                "kind": "relay",
                "members": [{ "name": "walk", "group": "body" }],
                "rgb": [10, 20, 30],
                "extra": true,
            }),
            json!({
                "kind": "relay",
                "members": [{ "name": "walk", "group": "body", "extra": 1 }],
                "rgb": [10, 20, 30],
            }),
        ] {
            assert!(
                from_value::<NamedEdit>(invalid.clone()).is_err(),
                "expected invalid relay edit to fail: {invalid}"
            );
        }

        let full_json = json!({
            "kind": "relay",
            "members": [{ "name": "walk", "group": "body" }],
            "rgb": [10, 20, 30],
        });
        let relay: NamedEdit = from_value(full_json.clone()).expect("relay should deserialize");
        assert_eq!(
            relay,
            NamedEdit::Relay {
                members: vec![NamedTarget {
                    name: "walk".into(),
                    group: "body".into(),
                }],
                rgb: [10, 20, 30],
            }
        );
        assert_eq!(to_value(&relay).expect("relay should serialize"), full_json);
    }
}
