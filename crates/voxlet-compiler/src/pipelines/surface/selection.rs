//! A transient reference to immutable source names, never packed particle
//! ordinals or screen coordinates. The document expands it before editing.
use super::{Patch, Shape};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PointSelection {
    pub revision: String,
    pub rep: String,
    pub part: String,
    pub patch: String,
    pub count: usize,
    /// Inclusive endpoints in the source patch's sorted name table.
    pub ranges: Vec<[String; 2]>,
}

impl PointSelection {
    /// Expand a selection for a read-only authoring operation on the same source.
    pub fn names_at(
        &self,
        revision: &str,
        rep: &str,
        part: &str,
        patch_id: &str,
        patch: &Patch,
    ) -> Result<BTreeSet<String>, String> {
        if self.revision != revision
            || self.rep != rep
            || self.part != part
            || self.patch != patch_id
        {
            return Err("selection belongs to a different revision or patch".into());
        }
        self.resolve(patch)
    }

    pub fn from_names(
        revision: &str,
        rep: &str,
        part: &str,
        patch: &str,
        names: &[String],
        ids: &BTreeSet<&str>,
    ) -> Result<Self, String> {
        let mut ranges: Vec<[&str; 2]> = Vec::new();
        let mut previous = None;
        for &id in ids {
            let index = names
                .binary_search_by(|name| name.as_str().cmp(id))
                .map_err(|_| format!("missing source point {part}/{patch}/{id}"))?;
            if let (Some(last), Some([_, end])) = (previous, ranges.last_mut()) {
                if index == last + 1 {
                    *end = id;
                    previous = Some(index);
                    continue;
                }
            }
            ranges.push([id, id]);
            previous = Some(index);
        }
        if ranges.is_empty() {
            return Err("empty source selection".into());
        }
        Ok(Self {
            revision: revision.into(),
            rep: rep.into(),
            part: part.into(),
            patch: patch.into(),
            count: ids.len(),
            ranges: ranges
                .into_iter()
                .map(|pair| pair.map(str::to_owned))
                .collect(),
        })
    }

    pub(crate) fn resolve(&self, patch: &Patch) -> Result<BTreeSet<String>, String> {
        let Shape::Points { points } = &patch.shape else {
            return Err("selection requires named source particles".into());
        };
        let mut ids = BTreeSet::new();
        let mut previous = None;
        for [first, last] in &self.ranges {
            if first > last
                || previous.is_some_and(|end| end >= first)
                || !points.contains_key(first)
                || !points.contains_key(last)
            {
                return Err("invalid or unresolved selection range".into());
            }
            for (id, _) in points.range(first.clone()..=last.clone()) {
                if !patch.point(id)?.1 {
                    return Err(format!("selection contains erased point {id}"));
                }
                ids.insert(id.clone());
            }
            previous = Some(last);
        }
        if ids.is_empty() || ids.len() != self.count {
            return Err("selection membership mismatch".into());
        }
        Ok(ids)
    }
}
