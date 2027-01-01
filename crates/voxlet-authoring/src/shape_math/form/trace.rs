//! Immutable provenance record for one static form drawing edit (nearest-neighbor
//! inverse rows or optional opt-in linear coverage lineage).
//! Binds the emitted lineage map to the exact base revision, source tile, and
//! mutation; the base revision, source tile, and mutation remain ground truth.
use super::NearestRows;
use crate::guard::Mutation;
use serde::{Deserialize, Serialize};
use voxlet_compiler::pipelines::sprite::parts::PngTile;

// Kept stable so existing serialized traces continue to deserialize and verify.
const VERSION: &str = "form_nearest_trace_v1";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct FormTrace {
    mutation: usize,
    provenance: String,
    rows: NearestRows,
}

fn provenance(
    base_revision: &str,
    mutation: usize,
    source: &PngTile,
    edit: &Mutation,
    rows: &NearestRows,
) -> Result<String, String> {
    crate::digest(&(VERSION, base_revision, mutation, source, edit, rows))
}

impl FormTrace {
    pub(crate) fn new(
        mutation: usize,
        base_revision: &str,
        source: &PngTile,
        edit: &Mutation,
        rows: NearestRows,
    ) -> Result<Self, String> {
        let provenance = provenance(base_revision, mutation, source, edit, &rows)?;
        Ok(Self {
            mutation,
            provenance,
            rows,
        })
    }

    pub(crate) fn byte_cost(&self) -> usize {
        size_of::<Self>()
            .saturating_add(self.provenance.len())
            .saturating_add(self.rows.byte_cost())
    }

    pub(crate) fn mutation(&self) -> usize {
        self.mutation
    }

    pub(crate) fn verified_rows(
        &self,
        base_revision: &str,
        source: &PngTile,
        edit: &Mutation,
    ) -> Result<&NearestRows, String> {
        let expected = provenance(base_revision, self.mutation, source, edit, &self.rows)?;
        if self.provenance != expected {
            return Err("form trace provenance mismatch".into());
        }
        Ok(&self.rows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shape_math::{expand, Task};
    use serde_json::json;
    use voxlet_compiler::entity::{Document, AUTHORING_VERSION};

    #[test]
    fn form_trace_roundtrips_and_rejects_tampering() {
        let tile = PngTile::from_rgba(2, 1, &[8, 9, 10, 127, 45, 46, 47, 255], [5, 1]).unwrap();
        let doc: Document = serde_json::from_value(json!({
            "schema_version":AUTHORING_VERSION,"entity_id":"sample",
            "parts":{"panel":{"role":"panel"}},"actions":{},
            "representations":{
                "ink":{"kind":"pixels","canvas":[12,6],"live":{
                    "tiles":{"original":&tile},
                    "layers":[{"part":"panel","pivot":[6,1],"sampling":"nearest","frames":["original"]}]
                }},
                "solid":{"kind":"surface","spacing":0.5,"nodes":{"panel":{"offset":[0,0,0],
                    "patches":{"strip":{"center":[0,0,0],"rotation_deg":[0,0,0],
                        "material":{"rgb":[33,44,55]},"shape":{"kind":"points","points":{
                            "rim":{"pos":[0,0,0],"normal":[0,0,1],"radius":0.5}}}}}}}}
            }
        }))
        .unwrap();
        let task: Task = serde_json::from_value(json!({
            "kind":"form","input":{
                "stations":[{"id":"a","at":0,"scale":[4,1]},{"id":"b","at":1,"scale":[4,1]}],
                "target":{"kind":"drawing","rep":"ink","part":"panel","origin":[6,1],
                    "expected_tile":"original","tile":"wide"}}
        }))
        .unwrap();
        let rev = doc.revision().unwrap();
        let expanded = expand(&doc, &rev, &[task]).unwrap();
        let edit = &expanded.changes[0];
        let encoded = serde_json::to_string(&expanded.form_traces[0]).unwrap();
        let decoded: FormTrace = serde_json::from_str(&encoded).unwrap();
        assert!(decoded.verified_rows(&rev, &tile, edit).is_ok());
        assert!(decoded.verified_rows("other", &tile, edit).is_err());
        let (mut bad_ord, mut moved, mut wrong_rep) = (decoded.clone(), tile.clone(), edit.clone());
        bad_ord.mutation += 1;
        moved.origin[0] -= 1;
        wrong_rep.rep = "other".into();
        assert!(bad_ord.verified_rows(&rev, &tile, edit).is_err());
        assert!(decoded.verified_rows(&rev, &moved, edit).is_err());
        assert!(decoded.verified_rows(&rev, &tile, &wrong_rep).is_err());
    }
}
