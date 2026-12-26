//! File layout shared by native publication and in-memory WebAssembly export.
use super::{Scene, Stage};
use serde::{Deserialize, Serialize};
use voxlet_format::{fnv1a_64, VoxletLimits, VoxletWorldBundle};

#[derive(Serialize, Deserialize)]
pub(crate) struct Manifest {
    stage: Stage,
    pub id: String,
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
        let bytes = self.world.encode_vxc().map_err(|e| e.to_string())?;
        let maps = serde_json::to_vec(&self.maps).map_err(|e| e.to_string())?;
        let id = digest(&self.stage, &bytes, &maps)?;
        Ok(Archive {
            manifest: Manifest {
                stage: self.stage,
                id,
            },
            bytes,
            maps,
        })
    }
}

impl Archive {
    pub fn decode(&self) -> Result<Scene, String> {
        if self.manifest.id != digest(&self.manifest.stage, &self.bytes, &self.maps)? {
            return Err("stale scene, cast or source map".into());
        }
        Ok(Scene {
            world: VoxletWorldBundle::decode_vxc(&self.bytes, &VoxletLimits::default())
                .map_err(|e| e.to_string())?,
            stage: self.manifest.stage.clone(),
            maps: serde_json::from_slice(&self.maps).map_err(|e| e.to_string())?,
        })
    }
}
