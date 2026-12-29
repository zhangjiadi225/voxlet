use super::{SourceMap, Stage};
use crate::playback::live_marker;
use glam::Vec3;
use std::collections::BTreeMap;
use voxlet_format::VoxletWorldBundle;

impl Stage {
    /// Bind the fitted revision, leaving the editable cast's names and
    /// additional offsets intact for rebinding when the artwork changes.
    pub(super) fn bind_interactions(
        &self,
        world: &mut VoxletWorldBundle,
        maps: &BTreeMap<String, SourceMap>,
    ) -> Result<(), String> {
        let links = &mut world.environment.interactions;
        for p in links.points_mut() {
            let map = self.source_map(maps, &p.actor);
            // Unequipped live layers still have animated pivots and anchors.
            // Use the fitted subtree, independent of visibility in any pose.
            if let (Ok(SourceMap::LiveLayers { .. }), Some(part)) = (&map, p.part.as_deref()) {
                self.check_attachment(&p.actor, part)?;
            }
            let Some(name) = p.anchor.take() else {
                continue;
            };
            let part = p
                .part
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| {
                    format!("{}: interaction anchor '{name}' requires a part", p.actor)
                })?;
            let key = format!("{}.{part}.{name}", p.actor);
            let local = match map.map_err(|e| format!("interaction anchor '{key}': {e}"))? {
                SourceMap::Surface { parts } => parts
                    .get(part)
                    .and_then(|node| node.anchors.get(&name))
                    .copied()
                    .map(Vec3::from)
                    .ok_or_else(|| format!("unknown interaction anchor '{key}'"))?,
                SourceMap::LiveLayers { canvas, .. } => {
                    // bind_equipment may have selected a per-instance rig.
                    let spec = world
                        .actors
                        .iter()
                        .find(|a| a.id == p.actor)
                        .ok_or_else(|| format!("{key}: missing fitted actor"))?;
                    let (_, local) =
                        live_marker(&world.rigs, &spec.rig_id, *canvas, part, Some(&name))
                            .map_err(|err| format!("interaction anchor '{key}': {err}"))?;
                    local
                }
                SourceMap::Pixels { .. } => {
                    return Err(format!(
                        "{key}: named interaction anchors require a surface or live 2D map"
                    ))
                }
            };
            let offset = local + Vec3::from(p.offset);
            if !offset.is_finite() {
                return Err(format!("non-finite interaction offset on '{key}'"));
            }
            p.offset = offset.to_array();
        }
        for contact in &links.contacts {
            let response = &contact.response;
            let Some(action) = &response.action else {
                continue;
            };
            let actor = self
                .cast
                .actors
                .get(&response.actor)
                .ok_or_else(|| format!("unknown response actor '{}'", response.actor))?;
            if self.cast.assets[&actor.asset].require_approved
                && !self.sources[&actor.asset].approved_actions.contains(action)
            {
                return Err(format!(
                    "{}: no project approval for interaction action {action}",
                    response.actor
                ));
            }
        }
        Ok(())
    }
}
