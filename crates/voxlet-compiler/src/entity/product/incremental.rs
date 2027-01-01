//! One checked generation. Immutable artifacts are shared only while their
//! dependencies match. A rejected attempt drops its own generation.
use super::{
    CompiledRepresentation, Document, Encoded, EntityBuildReport, Product, Representation,
    SourceMap, COMPILER_VERSION,
};
use crate::{
    entity::Edit,
    media::storage::content_hash,
    pipelines::surface::{JointBinding, Midpoint, PartMap},
    validator::validate_world_bundle,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    sync::Arc,
};
use voxlet_format::{
    chunks::SurfelCache, MotionClip3D, SurfelAsset, SurfelRigBinding, VoxletLimits,
};

#[derive(Clone, Default, Debug, Serialize, Deserialize)]
pub struct BuildWork {
    pub rebuilt_representations: Vec<String>,
    pub reused_representations: Vec<String>,
    pub rebuilt_surface_parts: BTreeMap<String, Vec<String>>,
    pub reused_surface_parts: BTreeMap<String, Vec<String>>,
    /// Surface representations where only the motion tracks were reassembled.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub updated_surface_tracks: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub reused_surface_clips: BTreeMap<String, Vec<String>>,
}

struct Output {
    encoded: Encoded,
    product: Product,
    cache: SurfelCache,
    // Only retained for multi-clip surfaces. Decoded preview rotations are
    // quantized and cannot be used as source values in the next asset pack.
    source_clips: BTreeMap<String, MotionClip3D>,
    parts: BTreeMap<String, u64>,
}

#[derive(Clone)]
pub struct Compilation {
    revision: String,
    outputs: BTreeMap<String, Arc<Output>>,
    work: BuildWork,
}

enum Base<'a> {
    Fresh,
    Stored(&'a Path, &'a EntityBuildReport),
    Edited {
        build: &'a Compilation,
        changed: Option<&'a BTreeSet<&'a str>>,
    },
}

type ParticleDraw = (SurfelAsset, SurfelRigBinding);

pub(crate) struct PartReuse<'a> {
    old: &'a Output,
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
        Some(Self { old, parts, assets })
    }

    pub(super) fn cache(&self) -> &SurfelCache {
        &self.old.cache
    }

    /// A paint stroke may change material without moving any address. Check the
    /// resulting map, including point order and signed zeros, before reusing JSON.
    pub(super) fn location_bytes(&self, locations: &SourceMap) -> Option<&[u8]> {
        let (SourceMap::Surface { parts: a }, SourceMap::Surface { parts: b }) =
            (&self.old.product.locations, locations)
        else {
            return None;
        };
        (a.len() == b.len()
            && a.iter()
                .zip(b)
                .all(|((ka, a), (kb, b))| ka == kb && a.same_addresses(b)))
        .then_some(&self.old.encoded.locations)
    }

    fn update_tracks(
        &self,
        doc: &Document,
        key: &str,
        changed: &BTreeSet<&str>,
        work: &mut BuildWork,
    ) -> Result<Product, String> {
        let Representation::Surface(model) = &doc.representations[key] else {
            return Err("expected particle representation".into());
        };
        let mut product = self.old.product.clone();
        let [rig] = product.bundle.rigs.as_mut_slice() else {
            return Err("expected one surface rig".into());
        };
        rig.clips = model.clips(doc, key, &mut rig.extensions, |id| {
            if changed.contains(id) {
                return None;
            }
            let clip = self.old.source_clips.get(id)?;
            work.reused_surface_clips
                .entry(key.into())
                .or_default()
                .push(id.into());
            Some(clip.clone())
        })?;
        let report = validate_world_bundle(&product.bundle, &VoxletLimits::default());
        if !report.is_valid() {
            return Err(report.errors.join(", "));
        }
        Ok(product)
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
        let mut bytes = serde_json::to_vec(&(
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
        // A three-joint skin also bakes the parent's rest offset into
        // its grandparent inverse bind. Motion keys never affect the mesh.
        if matches!(node.binding, JointBinding::Chain { .. }) {
            let p = doc.parts[part]
                .parent
                .as_deref()
                .ok_or("missing chain parent")?;
            let grandparent = doc.parts[p].parent.as_deref().map(|g| indices[g]);
            serde_json::to_writer(&mut bytes, &(grandparent, model.nodes[p].offset))
                .map_err(|e| e.to_string())?;
        }
        if !model.morph_targets.is_empty() || !model.materials.is_empty() {
            let part_morphs: BTreeMap<_, _> = model
                .morph_targets
                .iter()
                .filter(|(_, m)| m.part == part)
                .collect();
            if !part_morphs.is_empty() || !model.materials.is_empty() {
                serde_json::to_writer(&mut bytes, &(&part_morphs, &model.materials))
                    .map_err(|e| e.to_string())?;
            }
        }
        keys.insert(part.to_owned(), content_hash(&bytes));
    }
    Ok(keys)
}

impl Compilation {
    pub fn new(doc: &Document) -> Result<Self, String> {
        Self::build(doc, Base::Fresh)
    }

    /// Import the checked bytes of the active version, never a draft referred
    /// to by a caller. Older compiler versions rebuild on the next edit.
    pub fn reopen(doc: &Document, root: &Path, index: &EntityBuildReport) -> Result<Self, String> {
        if index.schema_version != doc.schema_version || index.entity_id != doc.entity_id {
            return Err("build index and source identity do not match".into());
        }
        Self::build(doc, Base::Stored(root, index))
    }

    pub fn edited<'a>(
        &self,
        doc: &Document,
        changes: impl IntoIterator<Item = (&'a str, &'a [Edit])>,
    ) -> Result<(Document, Self), String> {
        self.edited_observing(doc, changes, |_, _| Ok(()))
    }

    /// Observe actual refinement edges, indexed by zero-based edit order
    /// across all groups. Discard observations if any edit or build fails.
    pub fn edited_observing<'a>(
        &self,
        doc: &Document,
        changes: impl IntoIterator<Item = (&'a str, &'a [Edit])>,
        observe: impl FnMut(usize, Midpoint<'_>) -> Result<(), String>,
    ) -> Result<(Document, Self), String> {
        if doc.revision()? != self.revision {
            return Err("edits require the compiled base revision".into());
        }
        // Only these operations leave every surface node, parent and pivot
        // untouched. A mixed batch goes through the per-part dependency check.
        let changes: Vec<_> = changes.into_iter().collect();
        let changed: Option<BTreeSet<&str>> = changes
            .iter()
            .flat_map(|(_, edits)| *edits)
            .map(|edit| edit.change.track_action())
            .collect();
        let candidate = doc.apply_batch(changes, Some(&self.revision), observe)?;
        let result = Self::build(
            &candidate,
            Base::Edited {
                build: self,
                changed: changed.as_ref(),
            },
        )?;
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
        Self::replay_observing(doc, changes, |_, _| Ok(()))
    }

    /// Observe actual refinement edges while replaying from a fresh generation.
    pub fn replay_observing<'a>(
        doc: &Document,
        changes: impl IntoIterator<Item = (&'a str, &'a [Edit])>,
        observe: impl FnMut(usize, Midpoint<'_>) -> Result<(), String>,
    ) -> Result<(Document, Self), String> {
        let candidate = doc.apply_batch(changes, None, observe)?;
        let build = Self::new(&candidate)?;
        Ok((candidate, build))
    }

    fn build(doc: &Document, base: Base<'_>) -> Result<Self, String> {
        doc.validate()?;
        let revision = doc.revision()?;
        let mut outputs = BTreeMap::new();
        let mut work = BuildWork::default();
        for (key, rep) in &doc.representations {
            let dependency = doc.dependency(key)?;
            let (old, stored) = match base {
                Base::Fresh => (None, None),
                Base::Stored(root, index) => {
                    (None, index.representations.get(key).map(|r| (root, r)))
                }
                Base::Edited { build, .. } => (build.outputs.get(key), None),
            };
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
            let changed = match (&base, rep) {
                // Driven action edits may also add parameter tracks or change the
                // owning part of a discrete appearance channel. Rebuild the rig,
                // retaining the independent geometry draws through PartReuse.
                (Base::Edited { changed, .. }, Representation::Surface(_))
                    if !doc.uses_driver_features() =>
                {
                    *changed
                }
                _ => None,
            };
            let parts = match old {
                Some(out) if changed.is_some() => out.parts.clone(),
                _ => part_keys(doc, key)?,
            };
            let from_disk = stored.filter(|(_, r)| {
                matches(r) && r.asset.as_ref().is_some_and(|a| a.revision == revision)
            });
            let mut source_clips = BTreeMap::new();
            let (encoded, locations) = if let Some((root, rep)) = from_disk {
                work.reused_representations.push(key.clone());
                let encoded = Encoded::read(root, rep)?;
                encoded.verify_identity()?;
                let locations =
                    serde_json::from_slice(&encoded.locations).map_err(|e| e.to_string())?;
                (encoded, locations)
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
                let product = match (&reuse, changed) {
                    (Some(base), Some(changed)) => {
                        work.updated_surface_tracks.push(key.clone());
                        base.update_tracks(doc, key, changed, &mut work)?
                    }
                    _ => {
                        // Track edits preserve every live drawing, crop origin
                        // and source ID. Rebuild the keys from the source.
                        let drawings = match (&base, rep) {
                            (
                                Base::Edited {
                                    changed: Some(_), ..
                                },
                                Representation::Pixels(art),
                            ) if art.live.is_some() => old.map(|o| &o.product),
                            _ => None,
                        };
                        doc.compile_with(key, reuse.as_ref(), drawings)?
                    }
                };
                if matches!(rep, Representation::Surface(_)) && doc.actions.len() > 1 {
                    for clip in &product.bundle.rigs[0].clips {
                        if doc.actions.contains_key(&clip.id) {
                            source_clips.insert(clip.id.clone(), clip.clone());
                        }
                    }
                }
                doc.encode_product(key, revision.clone(), dependency, product, reuse.as_ref())?
            };
            let (bundle, cache) =
                voxlet_format::v6::decode_reusable(&encoded.preview, &VoxletLimits::default())
                    .map_err(|e| e.to_string())?;
            if bundle
                .rigs
                .iter()
                .flat_map(|rig| &rig.clips)
                .map(|clip| &clip.id)
                .ne(&encoded.report.clip_ids)
            {
                return Err("stale clip inventory".into());
            }
            outputs.insert(
                key.clone(),
                Arc::new(Output {
                    encoded,
                    product: Product { bundle, locations },
                    cache,
                    source_clips,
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
