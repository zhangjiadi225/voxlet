//! Inspect a pending change in its original cast without publishing it.
use super::{files, Index, Scene};
use crate::scene::{Inspection, Selection};
use serde::{Deserialize, Serialize};
use std::path::Path;
use voxlet_format::VoxletWorldBundle;

/// The scene chooses the project, representation and base. Only the actor
/// reference changes. The operation alone is not a stable preview identity.
#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ScenePreview {
    pub scene: String,
    pub scene_id: String,
    pub actor: String,
    pub operation_id: String,
    pub candidate_revision: String,
}

/// Does not expose an owned Scene that could be saved as an approved cast.
pub struct SceneView {
    scene: Scene,
    original_asset: Option<(String, String)>,
    pub base_scene_id: String,
    pub base_vxc_bytes: usize,
}

impl SceneView {
    /// With a preview, root is the library. For an ordinary read it is the
    /// self-contained scene directory, which needs no access to its sources.
    pub fn open(root: &Path, preview: Option<&ScenePreview>) -> Result<Self, String> {
        if let Some(req) = preview {
            let path = files::path(root, &req.scene)?;
            let (original, id, base_vxc_bytes) = Scene::open_identified(&path)?;
            if req.scene_id != id {
                return Err("preview scene_id does not match the saved scene".into());
            }
            let alias = original
                .stage
                .cast
                .actors
                .get(&req.actor)
                .ok_or("unknown preview actor")?
                .asset
                .clone();
            return Ok(Self {
                scene: req.replace(root, original, &alias)?,
                original_asset: Some((req.actor.clone(), alias)),
                base_scene_id: id,
                base_vxc_bytes,
            });
        }
        let (scene, base_scene_id, base_vxc_bytes) = Scene::open_identified(root)?;
        Ok(Self {
            scene,
            original_asset: None,
            base_scene_id,
            base_vxc_bytes,
        })
    }

    /// Use the saved selection namespace for explicit and default inspections.
    /// Splitting an alias never changes the camera or any actor's placement.
    pub fn inspect(&self, inspection: Option<Inspection>) -> Result<serde_json::Value, String> {
        let mut request = inspection
            .or_else(|| self.scene.stage.cast.acceptance.clone())
            .unwrap_or_default();
        if let (Some((id, alias)), Some(selection)) = (&self.original_asset, &request.selection) {
            let actor = self
                .scene
                .select_with_original_asset(selection, Some((id, alias)))?;
            request.selection = Some(Selection::Id { actor });
        }
        self.scene.inspect(&request)
    }

    pub fn scene(&self) -> &Scene {
        &self.scene
    }

    pub fn into_world(self) -> VoxletWorldBundle {
        self.scene.world
    }
}

impl ScenePreview {
    fn replace(&self, library: &Path, original: Scene, alias: &str) -> Result<Scene, String> {
        let mut cast = original.stage.cast;
        let mut reference = cast
            .assets
            .get(alias)
            .ok_or("missing preview asset")?
            .clone();
        let base = original
            .stage
            .sources
            .get(alias)
            .ok_or("missing preview source")?;
        let root = files::path(library, &reference.directory)?;
        let index = Index::open(&root)?;
        let entry = index
            .repository
            .operations
            .get(&self.operation_id)
            .ok_or("missing preview operation")?;
        let active = index.current(&root)?;
        if reference.revision.as_ref() != Some(&base.revision)
            || entry.base_revision != base.revision
            || active.report.revision != base.revision
            || active.report.artifacts.get(&reference.rep) != Some(&base.artifact)
            || active.calibration_revision != base.calibration_revision
            || entry.generation != index.repository.history.len()
        {
            return Err("preview base is stale or does not match the selected asset".into());
        }
        if entry.candidate_revision != self.candidate_revision {
            return Err("wrong preview candidate_revision".into());
        }
        active.source(&root)?;
        let draft = index.draft(&root, &self.operation_id)?;
        if draft.report.revision != self.candidate_revision
            || draft.build.entity_id != base.entity_id
            || draft.calibration_revision != base.calibration_revision
        {
            return Err("mismatched preview draft".into());
        }
        draft.verify(&root)?;
        draft.source(&root)?;

        // Keep the original alias for every other instance, including ones
        // with nondefault equipment. Resolve all unchanged sources as pinned.
        let shared = cast
            .actors
            .iter()
            .any(|(id, a)| *id != self.actor && a.asset == alias);
        let preview_alias = if shared {
            let mut name = format!("{alias}.draft");
            while cast.assets.contains_key(&name) || original.maps.contains_key(&name) {
                name.push('_');
            }
            cast.actors
                .get_mut(&self.actor)
                .ok_or("unknown preview actor")?
                .asset
                .clone_from(&name);
            name
        } else {
            // A shared original alias is checked by the ordinary pinned
            // resolver below. A sole instance would bypass that check.
            active.verify(&root)?;
            alias.to_owned()
        };
        reference.revision = Some(self.candidate_revision.clone());
        cast.assets.insert(preview_alias.clone(), reference);
        // Reuse even an automatically fitted camera. Otherwise the framing
        // could move with a geometry edit and invalidate a pixel comparison.
        cast.cameras = original.world.camera_presets;
        let (scene, _) = cast.resolve_with_draft(library, Some((&preview_alias, draft)), None)?;
        for (name, source) in &scene.stage.sources {
            if name != &preview_alias {
                let pinned = original
                    .stage
                    .sources
                    .get(name)
                    .ok_or("missing pinned source")?;
                if source.artifact != pinned.artifact
                    || source.calibration_revision != pinned.calibration_revision
                {
                    return Err(format!("{name}: preview would change another source"));
                }
            }
        }
        Ok(scene)
    }
}
