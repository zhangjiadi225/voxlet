//! One checked generation. Immutable artifacts are shared only while their
//! dependencies match. A rejected attempt drops its own generation.
use super::{
    CompiledRepresentation, Document, Encoded, EntityBuildReport, Product, Representation,
    SourceMap, COMPILER_VERSION,
};
use crate::{entity::Edit, media::storage::content_hash, pipelines::surface::PartMap};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::Path, sync::Arc};
use voxlet_format::{SurfelAsset, SurfelRigBinding};

#[derive(Clone, Default, Debug, Serialize, Deserialize)]
pub struct BuildWork {
    pub rebuilt_representations: Vec<String>,
    pub reused_representations: Vec<String>,
    pub rebuilt_surface_parts: BTreeMap<String, Vec<String>>,
    pub reused_surface_parts: BTreeMap<String, Vec<String>>,
}

struct Output {
    encoded: Encoded,
    product: Product,
    parts: BTreeMap<String, u64>,
}

#[derive(Clone)]
pub struct Compilation {
    revision: String,
    outputs: BTreeMap<String, Arc<Output>>,
    work: BuildWork,
}

type ParticleDraw = (SurfelAsset, SurfelRigBinding);

pub(crate) struct PartReuse<'a> {
    parts: BTreeMap<&'a str, &'a PartMap>,
    assets: BTreeMap<&'a str, (&'a SurfelAsset, &'a SurfelRigBinding)>,
}

impl<'a> PartReuse<'a> {
    fn new(old: &'a Output, keys: &BTreeMap<String, u64>) -> Option<Self> {
        let SourceMap::Surface { parts } = &old.product.locations else {
            return None;
        };
        let parts = parts
            .iter()
            .filter(|(name, _)| keys.contains_key(*name) && keys.get(*name) == old.parts.get(*name))
            .map(|(name, map)| (name.as_str(), map))
            .collect();
        let bundle = &old.product.bundle;
        let bindings: BTreeMap<_, _> = bundle
            .surfel_bindings
            .iter()
            .map(|b| (&b.surfel_id, b))
            .collect();
        let assets = bundle
            .surfels
            .iter()
            .filter_map(|a| Some((a.id.as_str(), (a, *bindings.get(&a.id)?))))
            .collect();
        Some(Self { parts, assets })
    }

    pub(crate) fn get(
        &self,
        part: &str,
    ) -> Result<Option<(PartMap, Option<ParticleDraw>)>, String> {
        let Some(map) = self.parts.get(part) else {
            return Ok(None);
        };
        let draw = if let Some(id) = &map.surfel_id {
            let &(asset, binding) = self
                .assets
                .get(id.as_str())
                .ok_or("missing retained particle draw")?;
            Some((asset.clone(), binding.clone()))
        } else {
            None
        };
        Ok(Some(((*map).clone(), draw)))
    }
}

/// A local mesh-free draw depends on its parent and child palette indices.
/// Parent world positions and clip tracks are recomputed on every assembly.
fn part_keys(doc: &Document, key: &str) -> Result<BTreeMap<String, u64>, String> {
    let Representation::Surface(model) = &doc.representations[key] else {
        return Ok(BTreeMap::new());
    };
    let mut keys = BTreeMap::new();
    let mut indices = BTreeMap::new();
    let inactive = doc.inactive_parts(&Default::default())?;
    for (i, part) in doc.part_order()?.into_iter().enumerate() {
        let node = model.nodes.get(part).ok_or("incomplete particle source")?;
        let parent = doc.parts[part].parent.as_deref().map(|p| indices[p]);
        indices.insert(part, i);
        let bytes = serde_json::to_vec(&(
            COMPILER_VERSION,
            &doc.entity_id,
            key,
            part,
            i,
            parent,
            model.spacing,
            model.double_sided,
            inactive.contains(part),
            node,
        ))
        .map_err(|e| e.to_string())?;
        keys.insert(part.to_owned(), content_hash(&bytes));
    }
    Ok(keys)
}

impl Compilation {
    pub fn new(doc: &Document) -> Result<Self, String> {
        Self::build(doc, None, None)
    }

    /// Import the checked bytes of the active version, never a draft referred
    /// to by a caller. Older compiler versions rebuild on the next edit.
    pub fn reopen(doc: &Document, root: &Path, index: &EntityBuildReport) -> Result<Self, String> {
        Self::build(doc, None, Some((root, index)))
    }

    pub fn edited<'a>(
        &self,
        doc: &Document,
        changes: impl IntoIterator<Item = (&'a str, &'a [Edit])>,
    ) -> Result<(Document, Self), String> {
        if doc.revision()? != self.revision {
            return Err("edits require the compiled base revision".into());
        }
        let candidate = doc.apply_batch(changes)?;
        let result = Self::build(&candidate, Some(self), None)?;
        if result.revision == self.revision {
            return Err("edit made no change".into());
        }
        Ok((candidate, result))
    }

    /// Acceptance never reads a previous generation or its part keys.
    pub fn replay<'a>(
        doc: &Document,
        changes: impl IntoIterator<Item = (&'a str, &'a [Edit])>,
    ) -> Result<(Document, Self), String> {
        let candidate = doc.apply_batch(changes)?;
        let build = Self::new(&candidate)?;
        Ok((candidate, build))
    }

    fn build(
        doc: &Document,
        previous: Option<&Self>,
        stored: Option<(&Path, &EntityBuildReport)>,
    ) -> Result<Self, String> {
        doc.validate()?;
        let revision = doc.revision()?;
        let mut outputs = BTreeMap::new();
        let mut work = BuildWork::default();
        for key in doc.representations.keys() {
            let dependency = doc.dependency(key)?;
            let old = previous.and_then(|p| p.outputs.get(key));
            let matches = |r: &CompiledRepresentation| {
                r.key == *key
                    && r.asset.as_ref().is_some_and(|a| {
                        a.compiler_version == COMPILER_VERSION && a.dependency == dependency
                    })
            };
            if let Some(out) = old.filter(|o| matches(&o.encoded.report)) {
                outputs.insert(key.clone(), Arc::clone(out));
                work.reused_representations.push(key.clone());
                continue;
            }
            let parts = part_keys(doc, key)?;
            let from_disk = stored
                .and_then(|(root, index)| index.representations.get(key).map(|r| (root, r)))
                .filter(|(_, r)| {
                    matches(r) && r.asset.as_ref().is_some_and(|a| a.revision == revision)
                });
            let encoded = if let Some((root, rep)) = from_disk {
                work.reused_representations.push(key.clone());
                Encoded::read(root, rep)?
            } else {
                work.rebuilt_representations.push(key.clone());
                let reuse = old.and_then(|o| PartReuse::new(o, &parts));
                for name in parts.keys() {
                    let group = if reuse
                        .as_ref()
                        .is_some_and(|r| r.parts.contains_key(name.as_str()))
                    {
                        &mut work.reused_surface_parts
                    } else {
                        &mut work.rebuilt_surface_parts
                    };
                    group.entry(key.clone()).or_default().push(name.clone());
                }
                doc.encode_with(key, revision.clone(), dependency, reuse.as_ref())?
            };
            let product = encoded.decode()?;
            outputs.insert(
                key.clone(),
                Arc::new(Output {
                    encoded,
                    product,
                    parts,
                }),
            );
        }
        Ok(Self {
            revision,
            outputs,
            work,
        })
    }

    pub fn revision(&self) -> &str {
        &self.revision
    }
    pub fn work(&self) -> &BuildWork {
        &self.work
    }
    pub fn product(&self, key: &str) -> Option<&Product> {
        self.outputs.get(key).map(|o| &o.product)
    }
    pub fn artifacts(&self) -> BTreeMap<String, String> {
        self.outputs
            .iter()
            .map(|(key, out)| {
                (
                    key.clone(),
                    out.encoded.report.asset.as_ref().unwrap().artifact.clone(),
                )
            })
            .collect()
    }
    /// Export a complete archive from this generation, including reused draws.
    pub fn archive(&self, doc: &Document) -> Result<super::EntityArchive, String> {
        if doc.revision()? != self.revision {
            return Err("source changed after evaluation".into());
        }
        doc.archive_outputs(
            &self.revision,
            self.outputs.values().map(|out| Ok(out.encoded.clone())),
        )
    }

    /// Persist exactly the bytes that passed through decode and evaluation.
    pub fn materialize(&self, doc: &Document, root: &Path) -> Result<EntityBuildReport, String> {
        if doc.revision()? != self.revision {
            return Err("source changed after evaluation".into());
        }
        let mut reps = BTreeMap::new();
        for (key, out) in &self.outputs {
            out.encoded.publish(root).map_err(|e| e.to_string())?;
            let mut report = out.encoded.report.clone();
            report
                .asset
                .as_mut()
                .ok_or("missing artifact metadata")?
                .revision
                .clone_from(&self.revision);
            reps.insert(key.clone(), report);
        }
        doc.save_source(root, &self.revision)?;
        Ok(doc.index(reps))
    }
}
