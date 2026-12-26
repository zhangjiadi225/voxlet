//! Optional subtrees use the part's existing parent-local offset and pose.
//! The authored defaults are separate from each actor's sparse overrides.
use super::Document;
use crate::{media::storage::check_id, recipe::Equipment};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Socket {
    pub parent: String,
    /// Option ID to direct child part ID. Children may have their own sockets.
    pub options: BTreeMap<String, String>,
    #[serde(default)]
    pub default: Option<String>,
}

pub type Sockets = BTreeMap<String, Socket>;

pub fn select_equipment(sockets: &Sockets, choices: &Equipment) -> Result<Equipment, String> {
    if let Some(id) = choices.keys().find(|id| !sockets.contains_key(*id)) {
        return Err(format!("missing socket {id}"));
    }
    sockets
        .iter()
        .map(|(id, slot)| {
            let selected = choices.get(id).unwrap_or(&slot.default);
            if let Some(name) = selected {
                if !slot.options.contains_key(name) {
                    return Err(format!("{id}: unknown option {name}"));
                }
            }
            Ok((id.clone(), selected.clone()))
        })
        .collect()
}

impl Document {
    pub(super) fn validate_sockets(&self) -> Result<(), String> {
        let mut roots = BTreeSet::new();
        for (id, slot) in &self.sockets {
            check_id(id).map_err(|e| e.to_string())?;
            if slot.options.is_empty() {
                return Err(format!("{id}: socket needs options"));
            }
            for (name, part) in &slot.options {
                check_id(name).map_err(|e| e.to_string())?;
                if self.parts.get(part).and_then(|p| p.parent.as_ref()) != Some(&slot.parent)
                    || !roots.insert(part)
                {
                    return Err(format!(
                        "{id}/{name}: {part} must be a unique direct child of {}",
                        slot.parent
                    ));
                }
            }
        }
        select_equipment(&self.sockets, &Equipment::new())?;
        Ok(())
    }

    pub fn inactive_parts(&self, choices: &Equipment) -> Result<BTreeSet<String>, String> {
        let selected = select_equipment(&self.sockets, choices)?;
        let mut off = BTreeSet::new();
        if selected.is_empty() {
            return Ok(off);
        }
        for (id, slot) in &self.sockets {
            for (name, part) in &slot.options {
                if selected[id].as_ref() != Some(name) {
                    off.insert(part.clone());
                }
            }
        }
        for id in self.part_order()? {
            if self.parts[id]
                .parent
                .as_ref()
                .is_some_and(|p| off.contains(p))
            {
                off.insert(id.to_owned());
            }
        }
        Ok(off)
    }
}
