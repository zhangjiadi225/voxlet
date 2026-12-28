//! Named uses and occupancy belong to the pinned cast. The current pose supplies
//! coordinates, never ownership or a guarantee of physical reachability.
use super::{Frame, Scene};
use crate::playback::{Marker, Replay};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use voxlet_sim::observation::ObservedFrame;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Site {
    pub actor: String,
    pub uses: BTreeSet<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub marker: Option<Marker>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub occupied_by: Option<String>,
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum SiteEdit {
    Place { site: Site },
    Remove {},
    Claim { actor: String },
    Release { actor: String },
}

#[cfg(not(target_arch = "wasm32"))]
impl super::Cast {
    pub(crate) fn edit_sites(&mut self, edits: BTreeMap<String, SiteEdit>) -> Result<(), String> {
        for (id, edit) in edits {
            match (edit, self.sites.get_mut(&id)) {
                (SiteEdit::Place { site }, old) => {
                    if site.occupied_by.is_some() || old.is_some_and(|s| s.occupied_by.is_some()) {
                        return Err(format!("{id}: place requires a free site"));
                    }
                    self.sites.insert(id, site);
                }
                (_, None) => return Err(format!("unknown site {id}")),
                (SiteEdit::Remove {}, Some(site)) if site.occupied_by.is_none() => {
                    self.sites.remove(&id);
                }
                (SiteEdit::Claim { actor }, Some(site)) if site.occupied_by.is_none() => {
                    site.occupied_by = Some(actor);
                }
                (SiteEdit::Release { actor }, Some(site))
                    if site.occupied_by.as_ref() == Some(&actor) =>
                {
                    site.occupied_by = None;
                }
                _ => return Err(format!("{id}: conflicting site occupancy")),
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct SiteQuery {
    /// Rank by world-space distance from this actor's observed root.
    pub near: Option<String>,
    pub purpose: Option<String>,
    pub available_only: bool,
}

impl Scene {
    pub(super) fn validate_sites(&self) -> Result<(), String> {
        let cast = &self.stage.cast;
        if cast.sites.is_empty() {
            return Ok(());
        }
        let observed = Replay::new(&self.world).at(0)?;
        let frame = Frame::new(self, &observed, [1, 1], Default::default())?;
        for (id, site) in &cast.sites {
            if id.trim().is_empty()
                || site.uses.is_empty()
                || site.uses.iter().any(|s| s.trim().is_empty())
            {
                return Err(format!("expected a named site with nonempty uses: {id}"));
            }
            if let Some(actor) = &site.occupied_by {
                if !cast.actors.contains_key(actor) {
                    return Err(format!("{id}: unknown occupant {actor}"));
                }
            }
            frame
                .world_point(&site.actor, site.marker.as_ref())
                .map_err(|e| format!("{id}: {e}"))?;
        }
        Ok(())
    }

    /// Sample the authored scene in isolation. Never advance a mounted simulation.
    pub fn sites(
        &self,
        query: &SiteQuery,
        time_ms: u32,
        camera: Option<&str>,
    ) -> Result<Value, String> {
        let mut replay = Replay::new(&self.world);
        if let Some(camera) = camera {
            replay.sim.camera = self.camera(camera)?;
        }
        let observed = replay.at(time_ms)?;
        let mut answer = query.sample(self, &observed, self.stage.cast.sites.iter())?;
        answer["camera"] = json!(camera);
        Ok(answer)
    }
}

impl SiteQuery {
    pub(crate) fn sample<'a>(
        &self,
        source: &dyn super::measure::MeasureSource,
        observed: &ObservedFrame,
        candidates: impl Iterator<Item = (&'a String, &'a Site)>,
    ) -> Result<Value, String> {
        let frame = Frame::new(source, observed, [1, 1], Default::default())?;
        let mut result = self.on_frame(&frame, candidates)?;
        result["time_ms"] = json!(observed.frame.time_ms);
        Ok(result)
    }

    pub(super) fn on_frame<'a>(
        &self,
        frame: &Frame<'_>,
        candidates: impl Iterator<Item = (&'a String, &'a Site)>,
    ) -> Result<Value, String> {
        let origin = self
            .near
            .as_deref()
            .map(|id| frame.world_point(id, None))
            .transpose()?;
        let mut sites = Vec::new();
        let mut unresolved = BTreeMap::new();
        for (id, site) in candidates {
            if (self.available_only && site.occupied_by.is_some())
                || self
                    .purpose
                    .as_ref()
                    .is_some_and(|purpose| !site.uses.contains(purpose))
            {
                continue;
            }
            match frame.world_point(&site.actor, site.marker.as_ref()) {
                Ok(point) => {
                    let distance = origin.map(|p| p.as_dvec3().distance(point.as_dvec3()));
                    sites.push((distance.unwrap_or(0.), json!({"id":id,"site":site,
                        "world":point.to_array(),"distance":distance,"available":site.occupied_by.is_none()})));
                }
                Err(error) => {
                    unresolved.insert(id, error);
                }
            }
        }
        // Stable sort preserves ID order at equal distances.
        sites.sort_by(|a, b| a.0.total_cmp(&b.0));
        Ok(json!({"near":self.near,
            "sites":sites.into_iter().map(|(_,site)|site).collect::<Vec<_>>(),"unresolved":unresolved}))
    }
}
