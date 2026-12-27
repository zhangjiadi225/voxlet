//! Large editable point tables live in immutable blocks next to the revision.
//! A standalone drawing or small surface remains a standalone editable document.
use super::{supports_authoring_version, Document, Representation};
use crate::{
    media::storage::{self, content_hash, local_path},
    pipelines::surface::{OrientedPoint, Shape},
};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, path::Path};
use voxlet_format::VoxletLimits;

const BLOCK_VERSION: u32 = 1;
const BLOCK_POINTS: usize = 1024;
const MIN_BLOCK: usize = BLOCK_POINTS / 4;
type Points = BTreeMap<String, OrientedPoint>;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    schema_version: u32,
    source_chunks: u32,
    revision: String,
    source: Document,
    groups: Vec<Group>,
}

#[derive(Serialize, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum Group {
    Points {
        rep: String,
        part: String,
        patch: String,
        blocks: Vec<String>,
    },
    Imported {
        samples: usize,
        blocks: Vec<String>,
    },
}

fn identifier(id: &str) -> Result<(), String> {
    if id.len() != 16 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("invalid source content ID".into());
    }
    Ok(())
}

fn store_block(
    block: &Points,
    emit: &mut impl FnMut(&str, &[u8]) -> Result<(), String>,
) -> Result<String, String> {
    let bytes = serde_json::to_vec(block).map_err(|e| e.to_string())?;
    let id = format!("{:016x}", content_hash(&bytes));
    emit(&format!("sources/blocks/{id}.json"), &bytes)?;
    Ok(id)
}

impl Document {
    fn large_tables(&self) -> bool {
        if self
            .model_provenance
            .as_ref()
            .is_some_and(|p| p.samples.len() > BLOCK_POINTS)
        {
            return true;
        }
        let mut count = 0usize;
        for rep in self.representations.values() {
            let Representation::Surface(model) = rep else {
                continue;
            };
            for patch in model.nodes.values().flat_map(|n| n.patches.values()) {
                if let Shape::Points { points } = &patch.shape {
                    if points.len() >= MIN_BLOCK {
                        count = count.saturating_add(points.len());
                    }
                    if count > BLOCK_POINTS {
                        return true;
                    }
                }
            }
        }
        false
    }

    pub(super) fn emit_source(
        &self,
        revision: &str,
        mut emit: impl FnMut(&str, &[u8]) -> Result<(), String>,
    ) -> Result<(), String> {
        let path = format!("sources/{revision}.json");
        if !self.large_tables() {
            return emit(
                &path,
                &serde_json::to_vec_pretty(self).map_err(|e| e.to_string())?,
            );
        }
        let mut remaining = VoxletLimits::default().max_uncompressed_bytes;
        let mut block_sink = |name: &str, bytes: &[u8]| {
            remaining = remaining
                .checked_sub(bytes.len())
                .ok_or("source blocks exceed the workspace budget")?;
            emit(name, bytes)
        };
        let mut source = self.clone();
        let mut groups = Vec::new();
        for (rep, representation) in &mut source.representations {
            let Representation::Surface(model) = representation else {
                continue;
            };
            for (part, node) in &mut model.nodes {
                for (patch, item) in &mut node.patches {
                    let Shape::Points { points } = &mut item.shape else {
                        continue;
                    };
                    if points.len() < MIN_BLOCK {
                        continue;
                    }
                    let mut blocks = Vec::new();
                    let mut block = Points::new();
                    // Bound each transfer. Anchors derived from stable point IDs
                    // resynchronize unchanged suffixes after insertion/removal.
                    for (name, point) in std::mem::take(points) {
                        let anchor = content_hash(name.as_bytes()).is_multiple_of(512);
                        block.insert(name, point);
                        if block.len() == BLOCK_POINTS || (block.len() >= MIN_BLOCK && anchor) {
                            blocks.push(store_block(&block, &mut block_sink)?);
                            block.clear();
                        }
                    }
                    if !block.is_empty() {
                        blocks.push(store_block(&block, &mut block_sink)?);
                    }
                    groups.push(Group::Points {
                        rep: rep.clone(),
                        part: part.clone(),
                        patch: patch.clone(),
                        blocks,
                    });
                }
            }
        }
        if let Some(model) = &mut source.model_provenance {
            let samples = std::mem::take(&mut model.samples);
            let mut blocks = Vec::new();
            for chunk in samples.chunks(BLOCK_POINTS) {
                let bytes = serde_json::to_vec(chunk).map_err(|e| e.to_string())?;
                let id = format!("{:016x}", content_hash(&bytes));
                block_sink(&format!("sources/blocks/{id}.json"), &bytes)?;
                blocks.push(id);
            }
            groups.push(Group::Imported {
                samples: samples.len(),
                blocks,
            });
        }
        let manifest = Manifest {
            schema_version: self.schema_version,
            source_chunks: BLOCK_VERSION,
            revision: revision.into(),
            source,
            groups,
        };
        let bytes = serde_json::to_vec_pretty(&manifest).map_err(|e| e.to_string())?;
        emit(&path, &bytes)
    }

    pub(super) fn save_source(&self, root: &Path, revision: &str) -> Result<(), String> {
        let file =
            local_path(root, &format!("sources/{revision}.json")).map_err(|e| e.to_string())?;
        if file.try_exists().map_err(|e| e.to_string())? {
            Self::read_source(root, revision)?;
            return Ok(());
        }
        self.emit_source(revision, |name, bytes| {
            let file = local_path(root, name).map_err(|e| e.to_string())?;
            if file.try_exists().map_err(|e| e.to_string())? {
                if fs::read(&file).map_err(|e| e.to_string())? != bytes {
                    return Err(format!("immutable source block changed: {name}"));
                }
                return Ok(());
            }
            storage::write_bytes(&file, bytes).map_err(|e| e.to_string())
        })
    }

    /// Load via a pinned revision. Both the individual files and the expanded
    /// source must match, including when opening a pre-block project.
    pub fn read_source(root: &Path, revision: &str) -> Result<Self, String> {
        identifier(revision)?;
        let file =
            local_path(root, &format!("sources/{revision}.json")).map_err(|e| e.to_string())?;
        let bytes = fs::read(&file)
            .map_err(|e| format!("cannot read editable source sources/{revision}.json ({e})"))?;
        Self::decode_source(&bytes, Some(revision), |id| {
            let path = local_path(root, &format!("sources/blocks/{id}.json"))
                .map_err(|e| e.to_string())?;
            fs::read(&path).map_err(|e| {
                format!("cannot read source block sources/blocks/{id}.json for {revision} ({e})")
            })
        })
    }

    /// The host supplies opaque blocks by content ID. Paths stay host-owned.
    pub fn decode_source(
        bytes: &[u8],
        expected: Option<&str>,
        mut fetch: impl FnMut(&str) -> Result<Vec<u8>, String>,
    ) -> Result<Self, String> {
        if let Ok(doc) = serde_json::from_slice::<Document>(bytes) {
            if let Some(revision) = expected {
                if doc.revision()? != revision {
                    return Err("source revision mismatch".into());
                }
            }
            doc.validate()?;
            return Ok(doc);
        }
        let mut manifest: Manifest = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
        if !supports_authoring_version(manifest.schema_version)
            || manifest.source.schema_version != manifest.schema_version
            || manifest.source_chunks != BLOCK_VERSION
            || manifest.groups.is_empty()
            || expected.is_some_and(|id| id != manifest.revision)
        {
            return Err("invalid source manifest or revision".into());
        }
        let mut budget = VoxletLimits::default().max_uncompressed_bytes;
        let mut read_block = |id: &str| -> Result<Vec<u8>, String> {
            identifier(id)?;
            let raw = fetch(id)?;
            budget = budget
                .checked_sub(raw.len())
                .ok_or("source blocks exceed the workspace budget")?;
            if format!("{:016x}", content_hash(&raw)) != id {
                return Err(format!("changed source block {id}"));
            }
            Ok(raw)
        };
        for group in manifest.groups {
            let (rep, part, patch, blocks) = match group {
                Group::Points {
                    rep,
                    part,
                    patch,
                    blocks,
                } => (rep, part, patch, blocks),
                Group::Imported { samples, blocks } => {
                    let model = manifest
                        .source
                        .model_provenance
                        .as_mut()
                        .ok_or("missing model provenance")?;
                    if !model.samples.is_empty()
                        || samples == 0
                        || samples > VoxletLimits::default().max_surfel_points_per_frame
                        || blocks.len() != samples.div_ceil(BLOCK_POINTS)
                    {
                        return Err("invalid import sample group".into());
                    }
                    for id in blocks {
                        let chunk: Vec<crate::pipelines::mesh::SurfelSourceSample> =
                            serde_json::from_slice(&read_block(&id)?).map_err(|e| e.to_string())?;
                        if chunk.len() != (samples - model.samples.len()).min(BLOCK_POINTS) {
                            return Err("invalid import sample block".into());
                        }
                        model.samples.extend(chunk);
                    }
                    continue;
                }
            };
            let Some(Representation::Surface(model)) =
                manifest.source.representations.get_mut(&rep)
            else {
                return Err("missing point representation".into());
            };
            let patch = model
                .nodes
                .get_mut(&part)
                .and_then(|n| n.patches.get_mut(&patch))
                .ok_or("missing chunked patch")?;
            let Shape::Points { points } = &mut patch.shape else {
                return Err("expected an explicit point patch".into());
            };
            if !points.is_empty() || blocks.is_empty() {
                return Err("duplicate or empty source group".into());
            }
            for id in blocks {
                let raw = read_block(&id)?;
                let values: Points = serde_json::from_slice(&raw).map_err(|e| e.to_string())?;
                if values.is_empty() || values.len() > BLOCK_POINTS {
                    return Err("invalid point block length".into());
                }
                for (name, point) in values {
                    if points.insert(name, point).is_some() {
                        return Err("duplicate point in source blocks".into());
                    }
                }
            }
        }
        if manifest.source.revision()? != manifest.revision {
            return Err("source revision mismatch".into());
        }
        manifest.source.validate()?;
        Ok(manifest.source)
    }
}
