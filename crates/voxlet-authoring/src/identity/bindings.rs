use super::{surface, Group, Links, Table};
use crate::playback::Particle;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use voxlet_compiler::entity::{Compilation, Document, Representation};

/// Confirmed named binding tables pinned to one exact project history entry.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bindings {
    pub entity_id: String,
    pub revision: String,
    pub tables: BTreeMap<String, Table>,
    pub pending: BTreeMap<String, Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transition_id: Option<String>,
}

impl Bindings {
    pub(crate) fn new(doc: &Document, build: &Compilation) -> Self {
        Self {
            entity_id: doc.entity_id.clone(),
            revision: build.revision().into(),
            tables: BTreeMap::new(),
            pending: BTreeMap::new(),
            previous_id: None,
            transition_id: None,
        }
    }

    pub fn id(&self) -> Result<String, String> {
        crate::digest(self)
    }

    pub(crate) fn check(&self, entity_id: &str, revision: &str) -> Result<(), String> {
        self.check_metadata(entity_id, revision)?;
        for table in self.tables.values() {
            check_table_structure(table, entity_id, revision)?;
        }
        Ok(())
    }

    pub(crate) fn validate(&self, doc: &Document, build: &Compilation) -> Result<(), String> {
        check_build(doc, build)?;
        self.check_metadata(&doc.entity_id, build.revision())?;
        for table in self.tables.values() {
            validate_table(table, doc, build)?;
        }
        Ok(())
    }

    pub(crate) fn save(
        &mut self,
        name: String,
        table: Table,
        doc: &Document,
        build: &Compilation,
    ) -> Result<(), String> {
        check_build(doc, build)?;
        if self.is_empty() {
            self.check_header(&doc.entity_id, build.revision())?;
        } else {
            self.check(&doc.entity_id, build.revision())?;
        }
        check_name(&name)?;
        validate_table(&table, doc, build)?;
        // Manual confirmation clears transition provenance and links to the prior nonempty record.
        self.previous_id = (!self.is_empty()).then(|| self.id()).transpose()?;
        self.transition_id = None;
        self.pending.remove(&name);
        self.tables.insert(name, table);
        Ok(())
    }

    /// Add one or more new confirmed binding slots in one atomic generation without overwriting.
    pub(super) fn linked(
        &self,
        additions: Vec<(String, Table)>,
        doc: &Document,
        build: &Compilation,
    ) -> Result<Self, String> {
        self.validate(doc, build)?;
        if additions.is_empty() {
            return Err("identity link requires at least one new binding".into());
        }
        let mut next = self.clone();
        next.previous_id = Some(self.id()?);
        next.transition_id = None;
        for (name, table) in additions {
            check_name(&name)?;
            if self.tables.contains_key(&name) {
                return Err(format!("identity binding {name} already exists"));
            }
            if self.pending.contains_key(&name) {
                return Err(format!("identity binding {name} is pending"));
            }
            if next.tables.contains_key(&name) {
                return Err(format!("duplicate identity binding {name}"));
            }
            validate_table(&table, doc, build)?;
            next.tables.insert(name, table);
        }
        Ok(next)
    }

    fn check_header(&self, entity_id: &str, revision: &str) -> Result<(), String> {
        if self.entity_id != entity_id || self.revision != revision {
            return Err("identity bindings belong to a different entity or revision".into());
        }
        Ok(())
    }

    fn check_metadata(&self, entity_id: &str, revision: &str) -> Result<(), String> {
        self.check_header(entity_id, revision)?;
        if self.is_empty() {
            return Err("identity bindings record must not be empty".into());
        }
        check_optional_hex_id(
            self.previous_id.as_deref(),
            "invalid previous identity binding id",
        )?;
        check_optional_hex_id(
            self.transition_id.as_deref(),
            "invalid identity transition id",
        )?;
        if self.transition_id.is_some() && self.previous_id.is_none() {
            return Err("identity transition requires a previous identity binding id".into());
        }
        if self.tables.is_empty() && self.transition_id.is_none() {
            return Err("pending-only identity bindings require a verified transition".into());
        }
        for name in self.tables.keys() {
            check_name(name)?;
            if self.pending.contains_key(name) {
                return Err(format!(
                    "identity binding {name} cannot be both confirmed and pending"
                ));
            }
        }
        for (name, reasons) in &self.pending {
            check_name(name)?;
            if reasons.is_empty() || reasons.iter().any(|r| r.trim().is_empty()) {
                return Err(format!(
                    "pending identity binding {name} requires nonempty reasons"
                ));
            }
        }
        Ok(())
    }

    fn is_empty(&self) -> bool {
        self.tables.is_empty() && self.pending.is_empty()
    }
}

fn is_hex_id(id: &str) -> bool {
    id.len() == 16 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn check_optional_hex_id(id: Option<&str>, error: &str) -> Result<(), String> {
    if id.is_some_and(|value| !is_hex_id(value)) {
        return Err(error.into());
    }
    Ok(())
}

pub(super) fn check_name(name: &str) -> Result<(), String> {
    if name.trim().is_empty() {
        return Err("identity binding name must not be blank".into());
    }
    Ok(())
}

pub(super) fn check_build(doc: &Document, build: &Compilation) -> Result<(), String> {
    if doc.revision()? != build.revision() {
        return Err("compiled build does not match document revision".into());
    }
    Ok(())
}

fn check_table_structure<'a>(
    table: &'a Table,
    entity_id: &str,
    revision: &str,
) -> Result<&'a [Group], String> {
    if table.entity_id != entity_id || table.revision != revision {
        return Err("identity table belongs to a different entity or revision".into());
    }
    let Links::Groups { groups } = &table.links else {
        return Err("persisted identity tables must use explicit groups".into());
    };
    Links::validate_groups(groups)?;
    Ok(groups)
}

fn validate_table(table: &Table, doc: &Document, build: &Compilation) -> Result<(), String> {
    let groups = check_table_structure(table, &doc.entity_id, build.revision())?;
    let cells: Vec<[u16; 2]> = groups
        .iter()
        .flat_map(|g| g.cells.iter().copied())
        .collect();
    doc.source_cells(
        &table.pixels,
        &table.part,
        &table.action,
        table.beat,
        &cells,
    )?;
    let Some(Representation::Surface(model)) = doc.representations.get(&table.surface) else {
        return Err("expected a particle representation".into());
    };
    let node = model.nodes.get(&table.part).ok_or("missing surface part")?;
    let particles: Vec<Particle> = groups
        .iter()
        .flat_map(|g| g.particles.iter().cloned())
        .collect();
    surface::materials(node, &particles, &table.part, || {
        build
            .product(&table.surface)
            .ok_or_else(|| "missing surface product".to_string())
    })?;
    Ok(())
}
