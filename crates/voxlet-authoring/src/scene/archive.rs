//! File layout shared by native publication and in-memory WebAssembly export.
use super::{Scene, Stage};
use serde::{Deserialize, Serialize};
use voxlet_format::{chunks::SurfelCache, fnv1a_64, VoxletLimits, VoxletWorldBundle};

#[derive(Serialize, Deserialize)]
pub(crate) struct Manifest {
    pub(crate) stage: Stage,
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) acceptance: Option<super::acceptance::Receipt>,
}

pub(crate) struct Archive {
    pub manifest: Manifest,
    pub bytes: Vec<u8>,
    pub maps: Vec<u8>,
}

fn digest(stage: &Stage, world: &[u8], maps: &[u8]) -> Result<String, String> {
    crate::digest(&(stage, fnv1a_64(world), fnv1a_64(maps)))
}

impl Scene {
    pub(crate) fn encode(self) -> Result<Archive, String> {
        self.encode_cached(None)
    }

    pub(crate) fn encode_cached(self, cache: Option<&SurfelCache>) -> Result<Archive, String> {
        let bytes =
            voxlet_format::v6::encode_with_cache(&self.world, cache).map_err(|e| e.to_string())?;
        let maps = serde_json::to_vec(&self.maps).map_err(|e| e.to_string())?;
        let id = digest(&self.stage, &bytes, &maps)?;
        let mut archive = Archive {
            manifest: Manifest {
                stage: self.stage,
                id,
                acceptance: None,
            },
            bytes,
            maps,
        };
        if archive.manifest.stage.cast.acceptance.is_some() {
            archive.manifest.acceptance = archive.unpack()?.receipt(&archive.manifest.id)?;
        }
        Ok(archive)
    }
}

impl Archive {
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn cast(&self) -> &super::Cast {
        &self.manifest.stage.cast
    }

    pub fn decode(&self) -> Result<Scene, String> {
        self.verify_digest()?;
        self.verify(self.unpack()?)
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn reusable(&self) -> Result<(Scene, SurfelCache), String> {
        self.verify_digest()?;
        let (world, cache) =
            voxlet_format::v6::decode_reusable(&self.bytes, &VoxletLimits::default())
                .map_err(|e| e.to_string())?;
        Ok((self.verify(self.with_world(world)?)?, cache))
    }

    fn verify_digest(&self) -> Result<(), String> {
        if self.manifest.id != digest(&self.manifest.stage, &self.bytes, &self.maps)? {
            return Err("stale scene, cast or source map".into());
        }
        Ok(())
    }
    fn verify(&self, scene: Scene) -> Result<Scene, String> {
        if scene.receipt(&self.manifest.id)? != self.manifest.acceptance {
            return Err("stale or missing scene acceptance".into());
        }
        Ok(scene)
    }
    fn unpack(&self) -> Result<Scene, String> {
        self.with_world(
            VoxletWorldBundle::decode_vxc(&self.bytes, &VoxletLimits::default())
                .map_err(|e| e.to_string())?,
        )
    }
    fn with_world(&self, world: VoxletWorldBundle) -> Result<Scene, String> {
        Ok(Scene {
            world,
            stage: self.manifest.stage.clone(),
            maps: serde_json::from_slice(&self.maps).map_err(|e| e.to_string())?,
        })
    }
}
