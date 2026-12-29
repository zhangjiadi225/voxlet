//! Cross-platform compiler boundary. Source identities stay out of positional runtime codecs.
mod incremental;
pub(crate) use incremental::PartReuse;
pub use incremental::{BuildWork, Compilation};

/// Compiler semantics and map layout. Keep archived source IDs independent.
const COMPILER_VERSION: u32 = 1;

use super::{
    CompiledRepresentation, Document, EntityBuildReport, Part, Representation, AUTHORING_VERSION,
};
use crate::media::storage::{self, content_hash, local_path, ScratchDir};
use crate::pipelines::sprite::parts::FrameMap;
use crate::pipelines::surface::PartMap;
use crate::validator::{validate_asset_pack, validate_world_bundle};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use voxlet_format::{AssetPackMeta, VoxletAssetPack, VoxletLimits, VoxletWorldBundle};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SourceMap {
    Pixels {
        frames: Vec<FrameMap>,
    },
    /// Source drawing names survive cropping and content deduplication.
    LiveLayers {
        canvas: [u16; 2],
        tiles: BTreeMap<String, voxlet_format::LayerTile>,
    },
    Surface {
        parts: BTreeMap<String, PartMap>,
    },
}

#[derive(Debug, Clone)]
pub struct Product {
    pub bundle: VoxletWorldBundle,
    pub locations: SourceMap,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AssetDescriptor {
    pub revision: String,
    pub artifact: String,
    #[serde(default)]
    pub dependency: String,
    #[serde(default)]
    pub compiler_version: u32,
    pub parts: BTreeMap<String, Part>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub sockets: super::Sockets,
    pub tags: Vec<String>,
    pub actor_id: String,
    pub rig_id: String,
    pub pack_path: String,
    pub locations_path: String,
}

pub struct EntityArchive {
    pub report: EntityBuildReport,
    pub files: BTreeMap<String, Vec<u8>>,
}

#[derive(Clone)]
pub struct Encoded {
    pub preview: Vec<u8>,
    pub pack: Vec<u8>,
    pub locations: Vec<u8>,
    pub report: CompiledRepresentation,
}

fn artifact_id(preview: &[u8], pack: &[u8], locations: &[u8]) -> String {
    format!(
        "{:016x}-{:016x}-{:016x}",
        content_hash(preview),
        content_hash(pack),
        content_hash(locations)
    )
}

impl Document {
    /// Excludes the other representations so a local edit can reuse their packages.
    pub fn dependency(&self, key: &str) -> Result<String, String> {
        let rep = self
            .representations
            .get(key)
            .ok_or("missing representation")?;
        // Only tracks affecting this representation invalidate its geometry.
        self.validate()?;
        let live = matches!(rep, Representation::Pixels(art) if art.live.is_some());
        let actions = self
            .actions
            .iter()
            .map(|(id, clip)| {
                (
                    id.clone(),
                    clip.effective(key, matches!(rep, Representation::Pixels(_)) && !live),
                )
            })
            .collect::<BTreeMap<_, _>>();
        let mut bytes = serde_json::to_vec(&(
            AUTHORING_VERSION,
            &self.entity_id,
            &self.display_name,
            &self.license,
            &self.tags,
            &self.parts,
            &actions,
            key,
            rep,
        ))
        .map_err(|e| e.to_string())?;
        // Rotation precision affects the compiled preview, so include the
        // encoding policy in the cache key for animated rigid surfaces.
        if let Representation::Surface(model) = rep {
            if model.nodes.values().any(|node| {
                matches!(node.binding, crate::pipelines::surface::JointBinding::Rigid)
                    && !node.patches.is_empty()
            }) && actions.values().any(|action| {
                !action.angles_deg.is_empty()
                    || !action.tracks.is_empty()
                    || !action.motion_links.is_empty()
            }) {
                bytes.extend_from_slice(b"rigid-surface-rotations-v1");
            }
        }
        if !self.sockets.is_empty() {
            serde_json::to_writer(&mut bytes, &self.sockets).map_err(|e| e.to_string())?;
        }
        if self.uses_driver_features() {
            let morph_targets = match rep {
                Representation::Surface(model) => Some((&model.morph_targets, &model.materials)),
                Representation::Pixels(_) => None,
            };
            let driver_tracks: BTreeMap<_, _> = self
                .actions
                .iter()
                .filter(|(_, a)| {
                    !a.param_tracks.is_empty()
                        || a.morph_tracks.contains_key(key)
                        || a.appearance_tracks.contains_key(key)
                })
                .map(|(id, a)| {
                    (
                        id,
                        (
                            &a.param_tracks,
                            a.morph_tracks.get(key),
                            a.appearance_tracks.get(key),
                        ),
                    )
                })
                .collect();
            let has_ext = !self.params.is_empty()
                || !self.drivers.is_empty()
                || !self.direction_variants.is_empty()
                || !driver_tracks.is_empty()
                || morph_targets.is_some_and(|(m, mat)| !m.is_empty() || !mat.is_empty());
            if has_ext {
                // Older pixel products hashed the mapping but omitted it from the rig.
                if matches!(rep, Representation::Pixels(_)) && !self.direction_variants.is_empty() {
                    bytes.extend_from_slice(b"directional-pixels-v1");
                }
                serde_json::to_writer(
                    &mut bytes,
                    &(
                        AUTHORING_VERSION,
                        &self.params,
                        &self.drivers,
                        &self.direction_variants,
                        &driver_tracks,
                        &morph_targets,
                    ),
                )
                .map_err(|e| e.to_string())?;
            }
        }
        Ok(format!("{:016x}", content_hash(&bytes)))
    }

    pub fn compile(&self, key: &str) -> Result<Product, String> {
        self.compile_with(key, None, None)
    }

    fn compile_with(
        &self,
        key: &str,
        previous: Option<&PartReuse<'_>>,
        drawings: Option<&Product>,
    ) -> Result<Product, String> {
        self.validate()?;
        let rep = self
            .representations
            .get(key)
            .ok_or_else(|| format!("unknown representation {key}"))?;
        let id = format!("{}_{}", self.entity_id, key);
        let (mut bundle, locations) = match rep {
            Representation::Surface(model) => {
                let (world, parts) = model.compile(self, key, &id, previous)?;
                (world, SourceMap::Surface { parts })
            }
            Representation::Pixels(art) => {
                if let Some(live) = &art.live {
                    let (world, tiles) = live.compile(self, art, key, &id, drawings)?;
                    (
                        world,
                        SourceMap::LiveLayers {
                            canvas: art.canvas,
                            tiles,
                        },
                    )
                } else {
                    let (world, frames) = art.compile(self, key, &id)?;
                    (world, SourceMap::Pixels { frames })
                }
            }
        };
        bundle.meta.title = self.display_name.clone();
        bundle.meta.author = String::new();
        let report = validate_world_bundle(&bundle, &VoxletLimits::default());
        if !report.is_valid() {
            return Err(report.errors.join(", "));
        }
        Ok(Product { bundle, locations })
    }

    pub fn encode(&self, key: &str) -> Result<Encoded, String> {
        self.encode_with(key, self.revision()?, self.dependency(key)?)
    }

    fn encode_with(
        &self,
        key: &str,
        revision: String,
        dependency: String,
    ) -> Result<Encoded, String> {
        let product = self.compile(key)?;
        self.encode_product(key, revision, dependency, product, None)
            .map(|(encoded, _)| encoded)
    }

    // Keep the typed location table that produced the JSON. Only the runtime
    // bundle has a lossy codec and must be decoded before evaluating a trial.
    fn encode_product(
        &self,
        key: &str,
        revision: String,
        dependency: String,
        Product { bundle, locations }: Product,
        previous: Option<&PartReuse<'_>>,
    ) -> Result<(Encoded, SourceMap), String> {
        let limits = VoxletLimits::default();
        let (kind, frames, resolution) = match &locations {
            SourceMap::LiveLayers { canvas: [w, h], .. } => {
                ("pixels", bundle.cards.len(), format!("{w}x{h}"))
            }
            SourceMap::Surface { .. } => {
                let count: usize = bundle.surfels.iter().map(|s| s.point_count()).sum();
                ("surface", 1, format!("{count} oriented particles"))
            }
            SourceMap::Pixels { frames } => {
                let card = &bundle.cards[0];
                (
                    "pixels",
                    frames.len(),
                    format!("{}x{}", card.width, card.height),
                )
            }
        };
        let actor = bundle.actors.first().ok_or("missing preview actor")?;
        let actor_id = actor.id.clone();
        let rig_id = actor.rig_id.clone();
        let preview = match previous {
            Some(reuse) => voxlet_format::v6::encode_with_cache(&bundle, Some(reuse.cache())),
            None => bundle.encode_vxc(),
        }
        .map_err(|e| e.to_string())?;
        let clip_ids = voxlet_format::v6::clip_ids(&preview, &limits).map_err(|e| e.to_string())?;

        let assets = VoxletAssetPack {
            meta: AssetPackMeta {
                id: format!("{}_{}", self.entity_id, key),
                name: self.display_name.clone(),
                version: dependency.clone(),
                author: String::new(),
                license: self.license.clone(),
                description: bundle.meta.description,
                tags: self.tags.clone(),
            },
            palette: None,
            bricks: bundle.bricks,
            cards: bundle.cards,
            rigs: bundle.rigs,
            surfels: bundle.surfels,
            surfel_bindings: bundle.surfel_bindings,
        };
        let checks = validate_asset_pack(&assets, &limits);
        if !checks.is_valid() {
            return Err(checks.errors.join(", "));
        }
        let pack = assets.encode_vxpack().map_err(|e| e.to_string())?;
        let bytes = match previous.and_then(|reuse| reuse.location_bytes(&locations)) {
            Some(bytes) => bytes.to_vec(),
            None => serde_json::to_vec(&locations).map_err(|e| e.to_string())?,
        };
        let artifact = artifact_id(&preview, &pack, &bytes);
        let root = format!("reps/{artifact}");
        let report = CompiledRepresentation {
            kind: kind.into(),
            key: key.into(),
            frames,
            resolution,
            clip_ids,
            vxc_bytes: preview.len(),
            vxc_path: format!("{root}/scene.vxc"),
            asset: Some(AssetDescriptor {
                revision,
                artifact,
                dependency,
                compiler_version: COMPILER_VERSION,
                parts: self.parts.clone(),
                sockets: self.sockets.clone(),
                tags: self.tags.clone(),
                actor_id,
                rig_id,
                pack_path: format!("{root}/asset.vxpack"),
                locations_path: format!("{root}/locations.json"),
            }),
        };
        let encoded = Encoded {
            preview,
            pack,
            locations: bytes,
            report,
        };
        Ok((encoded, locations))
    }

    /// Publish the index last. A partial build can add representations of this same revision.
    pub fn build(&self, out: &Path, only: Option<&str>) -> Result<EntityBuildReport, String> {
        let output = super::directory::BuildDirectory::open(out)?;
        let previous = only.and(output.previous.as_ref());
        let report = self.materialize(out, only, previous)?;
        output.publish(&report)?;
        Ok(report)
    }

    /// Write immutable artifacts only. The revision owner decides when to switch the index.
    pub fn materialize(
        &self,
        out: &Path,
        only: Option<&str>,
        previous: Option<&EntityBuildReport>,
    ) -> Result<EntityBuildReport, String> {
        self.validate()?;
        if only.is_some_and(|key| !self.representations.contains_key(key)) {
            return Err("unknown representation".into());
        }
        let mut representations = BTreeMap::new();
        let revision = self.revision()?;
        for key in self.representations.keys() {
            let dependency = self.dependency(key)?;
            if let Some(rep) = previous.and_then(|prev| prev.representations.get(key)) {
                if rep.asset.as_ref().is_some_and(|a| {
                    a.compiler_version == COMPILER_VERSION && a.dependency == dependency
                }) && rep.verify(out).is_ok()
                {
                    let mut reused = rep.clone();
                    if let Some(a) = &mut reused.asset {
                        a.revision = revision.clone();
                    }
                    representations.insert(key.clone(), reused);
                    continue;
                }
            }
            if only.is_some_and(|v| v != key) {
                continue;
            }
            let output = self.encode_with(key, revision.clone(), dependency)?;
            output.publish(out).map_err(|e| e.to_string())?;
            representations.insert(key.clone(), output.report);
        }
        self.save_source(out, &revision)?;
        Ok(self.index(representations))
    }

    /// Serialize a fresh, portable build in memory. The relative paths and index
    /// are identical to materialize(), including the editable source revision.
    pub fn archive(&self, only: Option<&str>) -> Result<EntityArchive, String> {
        self.validate()?;
        let revision = self.revision()?;
        let outputs = self
            .representations
            .keys()
            .filter(|k| only.is_none_or(|v| v == *k))
            .map(|key| self.encode_with(key, revision.clone(), self.dependency(key)?));
        self.archive_outputs(&revision, outputs)
    }

    fn archive_outputs(
        &self,
        revision: &str,
        outputs: impl Iterator<Item = Result<Encoded, String>>,
    ) -> Result<EntityArchive, String> {
        let mut files = BTreeMap::new();
        let mut representations = BTreeMap::new();
        for encoded in outputs {
            let encoded = encoded?;
            let mut report = encoded.report;
            let asset = report.asset.as_mut().ok_or("missing asset identity")?;
            asset.revision = revision.to_owned();
            files.insert(report.vxc_path.clone(), encoded.preview);
            files.insert(asset.pack_path.clone(), encoded.pack);
            files.insert(asset.locations_path.clone(), encoded.locations);
            representations.insert(report.key.clone(), report);
        }
        if representations.is_empty() {
            return Err("unknown representation".into());
        }
        let report = self.index(representations);
        self.emit_source(revision, |name, bytes| {
            files.insert(name.to_owned(), bytes.to_vec());
            Ok(())
        })?;
        files.insert(
            "entity-build.json".into(),
            serde_json::to_vec_pretty(&report).map_err(|e| e.to_string())?,
        );
        Ok(EntityArchive { report, files })
    }

    fn index(
        &self,
        representations: BTreeMap<String, CompiledRepresentation>,
    ) -> EntityBuildReport {
        EntityBuildReport {
            schema_version: self.schema_version,
            entity_id: self.entity_id.clone(),
            display_name: self.display_name.clone(),
            license: self.license.clone(),
            anchor_asset_path: None,
            resolved_storyboard_path: None,
            primary_vxc_path: representations
                .values()
                .next()
                .map(|rep| rep.vxc_path.clone()),
            representations,
        }
    }
}

impl Encoded {
    pub fn read(root: &Path, rep: &CompiledRepresentation) -> Result<Self, String> {
        let a = rep
            .asset
            .as_ref()
            .ok_or("missing editable asset metadata")?;
        let read = |p: &str| {
            fs::read(local_path(root, p).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
        };
        Ok(Self {
            preview: read(&rep.vxc_path)?,
            locations: read(&a.locations_path)?,
            pack: read(&a.pack_path)?,
            report: rep.clone(),
        })
    }
    fn verify_identity(&self) -> Result<(), String> {
        let info = self
            .report
            .asset
            .as_ref()
            .ok_or("missing artifact identity")?;
        if info.artifact != artifact_id(&self.preview, &self.pack, &self.locations) {
            return Err("stale artifact or map".into());
        }
        Ok(())
    }

    /// Inspect the same quantized data a host will load, paired with its exact source map.
    pub fn decode(&self) -> Result<Product, String> {
        self.verify_identity()?;
        Ok(Product {
            bundle: VoxletWorldBundle::decode_vxc(&self.preview, &VoxletLimits::default())
                .map_err(|e| e.to_string())?,
            locations: serde_json::from_slice(&self.locations).map_err(|e| e.to_string())?,
        })
    }

    fn publish(&self, out: &Path) -> std::io::Result<()> {
        let info = self.report.asset.as_ref().unwrap();
        let target = local_path(out, &format!("reps/{}", info.artifact))?;
        if target.exists() {
            return self.report.verify(out);
        }
        let stage = ScratchDir::new(target.parent().unwrap())?;
        for (name, bytes) in [
            ("scene.vxc", &self.preview),
            ("asset.vxpack", &self.pack),
            ("locations.json", &self.locations),
        ] {
            fs::write(stage.path().join(name), bytes)?;
        }
        stage.publish(&target)
    }
}

impl CompiledRepresentation {
    pub fn verify(&self, root: &Path) -> std::io::Result<()> {
        let asset = self
            .asset
            .as_ref()
            .ok_or_else(|| storage::invalid("no artifact identity"))?;
        let read = |p: &str| fs::read(local_path(root, p)?);
        let preview = read(&self.vxc_path)?;
        let actual = artifact_id(
            &preview,
            &read(&asset.pack_path)?,
            &read(&asset.locations_path)?,
        );
        if actual != asset.artifact {
            return Err(storage::invalid("stale or modified entity output"));
        }
        let clips = voxlet_format::v6::clip_ids(&preview, &VoxletLimits::default())
            .map_err(|e| storage::invalid(e.to_string()))?;
        if clips != self.clip_ids {
            return Err(storage::invalid("stale clip inventory"));
        }
        Ok(())
    }
}
