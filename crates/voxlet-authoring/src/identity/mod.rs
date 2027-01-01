//! Bidirectional source lookup and guarded color proposals. No render indices,
//! camera coordinates or geometric correspondence guesses are persisted.
mod action;
mod bindings;
mod deform;
mod flow;
mod impact;
mod import;
mod links;
pub mod migration;
mod named;
mod partition;
mod surface;
pub use action::{ActionDestination, ActionMatch};
pub use bindings::Bindings;
pub use import::{suggest_import, ImportRegion};
pub use links::{Group, Links, Selector, Table};
pub(crate) use named::{catalog, inspect_target, plan_edit};
pub use named::{
    CoordinateSurface, DrawingDeform, DrawingFlow, NamedEdit, NamedTarget, SurfaceAdapt,
    SurfaceDeform, SurfaceFlow,
};

use crate::guard::{Mutation, Policy};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::borrow::Borrow;
use voxlet_compiler::{
    entity::{Change, Document, Edit, Product, Representation},
    pipelines::surface::Material,
};

struct Selection {
    group: Group,
    source_frame: usize,
    rgba: Vec<[u8; 4]>,
    materials: Vec<Material>,
}

fn select<P: Borrow<Product>>(
    table: &Table,
    from: &Selector,
    doc: &Document,
    revision: &str,
    load: impl FnOnce(&str) -> Result<P, String>,
) -> Result<Selection, String> {
    if table.entity_id != doc.entity_id || table.revision != revision {
        return Err("identity table belongs to a different entity or revision".into());
    }
    let group = table.links.select(from)?;
    select_group(table, group, doc, load)
}

fn select_group<P: Borrow<Product>>(
    table: &Table,
    group: Group,
    doc: &Document,
    load: impl FnOnce(&str) -> Result<P, String>,
) -> Result<Selection, String> {
    let (source_frame, rgba) = doc.source_cells(
        &table.pixels,
        &table.part,
        &table.action,
        table.beat,
        &group.cells,
    )?;
    let Some(Representation::Surface(model)) = doc.representations.get(&table.surface) else {
        return Err("expected a particle representation".into());
    };
    let node = model.nodes.get(&table.part).ok_or("missing surface part")?;
    let materials =
        surface::materials(node, &group.particles, &table.part, || load(&table.surface))?;
    Ok(Selection {
        group,
        source_frame,
        rgba,
        materials,
    })
}

fn paint(table: &Table, selected: &Selection, rgb: [u8; 3]) -> Result<Vec<Mutation>, String> {
    let mut changes = Vec::new();
    if selected.rgba.iter().any(|c| c[..3] != rgb) {
        changes.push(Mutation {
            rep: table.pixels.clone(),
            ops: vec![Edit {
                part: table.part.clone(),
                change: Change::PaintCells {
                    action: table.action.clone(),
                    beat: table.beat,
                    cells: selected.group.cells.clone(),
                    rgb,
                },
            }],
        });
    }
    let ops = surface::paint(table, &selected.group.particles, &selected.materials, rgb);
    if !ops.is_empty() {
        changes.push(Mutation {
            rep: table.surface.clone(),
            ops,
        });
    }
    if changes.is_empty() {
        return Err("identity already has the requested color".into());
    }
    Ok(changes)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub table: Table,
    pub from: Selector,
    /// Omission is read-only. Supplying a color proposes the same RGB on both sides.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rgb: Option<[u8; 3]>,
}

impl Request {
    pub(crate) fn evaluate<P: Borrow<Product>>(
        &self,
        doc: &Document,
        policy: &Policy,
        revision: &str,
        load: impl FnOnce(&str) -> Result<P, String>,
    ) -> Result<Value, String> {
        let t = &self.table;
        let selected = select(t, &self.from, doc, revision, load)?;
        let mut result = json!({
            "part": t.part,
            "group": &selected.group,
            "source_frame": selected.source_frame,
            "rgba": &selected.rgba,
            "materials": &selected.materials
        });
        let Some(rgb) = self.rgb else {
            return Ok(result);
        };

        let changes = paint(t, &selected, rgb)?;
        // These color-only edits preserve all addresses by construction.
        // The caller retains the original table until the exact candidate is accepted.
        let trial = policy.trial(doc, &changes)?;
        let mut next = t.clone();
        next.revision.clone_from(&trial.after.revision);
        result["proposal"] = json!({
            "base_revision": revision,
            "changes": changes,
            "candidate_revision": trial.after.revision,
            "eligible": trial.eligible,
            "configured": trial.configured,
            "stop": trial.stop,
            "requires_visual_review": policy.needs_review(),
            "next_table": next
        });
        Ok(result)
    }
}
