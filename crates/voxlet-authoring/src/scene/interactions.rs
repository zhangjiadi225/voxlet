use super::{fittings::Fittings, Cast, Provenance, SourceMap};
use glam::Vec3;
use std::collections::BTreeMap;
use voxlet_format::interactions::Interactions;

impl Cast {
    /// Resolve names in the fitted asset's map, leaving the cast editable.
    /// A refreshed asset revision can move an anchor without editing the cast.
    pub(super) fn bind_interactions(
        &self,
        links: &mut Interactions,
        fittings: &Fittings,
        sources: &BTreeMap<String, Provenance>,
    ) -> Result<(), String> {
        for p in links.points_mut() {
            let Some(name) = p.anchor.take() else {
                continue;
            };
            let part = p
                .part
                .as_deref()
                .ok_or("an interaction anchor requires a part")?;
            let actor = self
                .actors
                .get(&p.actor)
                .ok_or_else(|| format!("unknown actor '{}'", p.actor))?;
            let map = fittings
                .actors
                .get(&p.actor)
                .map_or(&actor.asset, |fit| &fit.map);
            let Some(SourceMap::Surface { parts }) = fittings.maps.get(map) else {
                return Err(format!(
                    "{}: named interaction anchors require a surface map",
                    p.actor
                ));
            };
            let local = parts
                .get(part)
                .and_then(|node| node.anchors.get(&name))
                .ok_or_else(|| format!("unknown interaction anchor '{}.{part}.{name}'", p.actor))?;
            p.offset = (Vec3::from(*local) + Vec3::from(p.offset)).to_array();
        }
        for contact in &links.contacts {
            let response = &contact.response;
            let Some(action) = &response.action else {
                continue;
            };
            let actor = self
                .actors
                .get(&response.actor)
                .ok_or_else(|| format!("unknown response actor '{}'", response.actor))?;
            if self.assets[&actor.asset].require_approved
                && !sources[&actor.asset].approved_actions.contains(action)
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
