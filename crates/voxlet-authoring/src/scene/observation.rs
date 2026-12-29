use super::measure::{Frame, Probe};
use super::{set_action, Scene};
use crate::playback::{Marker, Replay};
use glam::Vec3;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use voxlet_compiler::pipelines::surface::probes::Detail;
use voxlet_sim::camera::CameraState;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "by", rename_all = "snake_case", deny_unknown_fields)]
pub enum Selection {
    Id {
        actor: String,
    },
    Leftmost {
        camera: String,
        #[serde(default)]
        asset: Option<String>,
    },
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Inspection {
    /// Only reduce the response, never the samples used for acceptance.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub summary_only: bool,
    pub selection: Option<Selection>,
    pub times_ms: Vec<u32>,
    pub markers: Vec<Marker>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub site_filter: Option<super::SiteQuery>,
    pub views: Vec<String>,
    pub viewport: Option<[u32; 2]>,
    pub detail: Detail,
    pub probes: BTreeMap<String, Probe>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub expect: BTreeMap<String, super::Expect>,
}

impl Scene {
    pub fn camera(&self, id: &str) -> Result<CameraState, String> {
        self.world
            .camera_presets
            .iter()
            .find(|c| c.id == id)
            .map(CameraState::from)
            .ok_or_else(|| format!("missing camera {id}"))
    }
    /// Screen order is a selection at time zero, never a persistent reference.
    pub fn select(&self, selection: &Selection) -> Result<String, String> {
        self.select_with_original_asset(selection, None)
    }

    /// A private draft alias must remain selectable under the saved asset name.
    pub(crate) fn select_with_original_asset(
        &self,
        selection: &Selection,
        original: Option<(&str, &str)>,
    ) -> Result<String, String> {
        let actors = &self.stage.cast.actors;
        match selection {
            Selection::Id { actor } => actors
                .get_key_value(actor)
                .map(|(id, _)| id.clone())
                .ok_or_else(|| format!("unknown actor {actor}")),
            Selection::Leftmost { camera, asset } => {
                let cam = self.camera(camera)?;
                let (origin, right, ..) = cam.ortho_basis(1.);
                let mut ranked: Vec<_> = actors
                    .iter()
                    .filter(|(id, actor)| {
                        let alias = match original {
                            Some((target, alias)) if target == id.as_str() => alias,
                            _ => actor.asset.as_str(),
                        };
                        asset.as_deref().is_none_or(|key| key == alias)
                    })
                    .map(|(id, a)| ((Vec3::from(a.position) - origin).dot(right), id))
                    .collect();
                ranked.sort_by(|a, b| a.0.total_cmp(&b.0));
                let (x, id) = ranked.first().ok_or("no matching actor")?;
                if ranked.get(1).is_some_and(|p| (p.0 - x).abs() < 1e-4) {
                    return Err("ambiguous horizontal anchor positions, specify an actor ID".into());
                }
                Ok((*id).clone())
            }
        }
    }

    pub fn perform(&mut self, selection: &Selection, action: &str) -> Result<String, String> {
        let id = self.select(selection)?;
        let entry = &self.stage.cast.actors[&id];
        if self.stage.cast.assets[&entry.asset].require_approved
            && !self.stage.sources[&entry.asset]
                .approved_actions
                .iter()
                .any(|a| a == action)
        {
            return Err(format!("no approval for {action}"));
        }
        let target = self
            .world
            .actors
            .iter()
            .position(|a| a.id == id)
            .ok_or("missing actor")?;
        let previous = self.world.actors[target].behavior.clone();
        set_action(
            &self.world.rigs,
            &mut self.world.actors[target],
            action,
            0,
            entry.sync_group.as_deref(),
        )?;
        // Probe the new behavior before committing it to the cast. A failed
        // edit must leave both the replay clock and the authored action intact.
        if let Err(error) = self.validate_sites() {
            self.world.actors[target].behavior = previous;
            return Err(error);
        }
        let entry = self
            .stage
            .cast
            .actors
            .get_mut(&id)
            .ok_or("missing cast member")?;
        entry.action = action.into();
        entry.phase_ms = 0;
        Ok(id)
    }

    pub(super) fn sample(&self, req: &Inspection) -> Result<(Option<String>, Vec<Value>), String> {
        let focus = req.selection.as_ref().map(|s| self.select(s)).transpose()?;
        let mut result = vec![];
        let views = if req.views.is_empty() {
            self.world
                .camera_presets
                .iter()
                .map(|c| c.id.clone())
                .collect()
        } else {
            req.views.clone()
        };
        let times = if req.times_ms.is_empty() {
            &[0][..]
        } else {
            &req.times_ms
        };
        let screen_regions = req
            .probes
            .values()
            .any(|p| matches!(p, Probe::Region { .. }))
            && self.world.rigs.iter().any(|rig| {
                rig.extensions.as_ref().is_some_and(|ext| {
                    ext.drivers
                        .iter()
                        .any(|driver| driver.scope == voxlet_format::RigDriverScope::ViewRelative)
                })
            });
        for id in &views {
            let mut replay = Replay::new(&self.world);
            replay.sim.camera = self.camera(id)?;
            for &t in times {
                let observed = replay.at(t)?;
                let camera = observed.frame.camera;
                let viewport = req.viewport.unwrap_or([640, 480]);
                let frame = Frame::new(self, &observed, viewport, req.detail)?;
                let (origin, right, up, forward, ..) = camera.ortho_basis(1.);
                let mut actors = vec![];
                for (actor, spec) in &self.stage.cast.actors {
                    if !observed.actors.iter().any(|p| p.actor_id == *actor) {
                        actors.push(json!({"actor":actor,"asset":spec.asset,"status":"no_visual_evaluation"}));
                        continue;
                    }
                    let pose = observed.actor(actor)?;
                    let offset = pose.root.transform_point3(Vec3::ZERO) - origin;
                    let mut markers = vec![];
                    if focus.as_ref().is_none_or(|f| f == actor) {
                        for marker in &req.markers {
                            markers.push(frame.observe(actor, marker)?);
                        }
                    }
                    let mut sample = json!({"actor":actor,"asset":spec.asset,"requested_clip":pose.requested,"clip":pose.resolved,"transitioning":pose.transitioning,"clock_ms":pose.clock_ms,
                        "root":pose.root.transform_point3(Vec3::ZERO).to_array(),"camera_xyz":[offset.dot(right),offset.dot(up),offset.dot(forward)],
                        "cards":pose.cards.len(),"particle_draws":pose.surfels.len(),"markers":markers});
                    if pose.variant_basis.is_some()
                        && replay
                            .sim
                            .matches_action(pose, &pose.requested, camera.yaw_rad)
                    {
                        sample["variant_basis"] = json!(pose.variant_basis);
                    }
                    actors.push(sample);
                }
                // Screen selection sees the corrected draws. Contacts, world
                // rays and marker locations keep the shared physical pose.
                let projected = screen_regions.then(|| replay.screen_view(&observed, camera));
                let screen = projected
                    .as_ref()
                    .map(|view| Frame::new(self, view, viewport, req.detail))
                    .transpose()?;
                let sites = req
                    .site_filter
                    .as_ref()
                    .map(|filter| filter.on_frame(&frame, self.stage.cast.sites.iter()))
                    .transpose()?;
                let probes = frame.measure(&self.stage, &req.probes, screen.as_ref());
                let mut sample = json!({"camera":id,"time_ms":observed.frame.time_ms,"actors":actors,"viewport":viewport,"probes":probes,"work":frame.work});
                if let Some(sites) = sites {
                    sample["site_query"] = sites;
                }
                result.push(sample);
            }
        }
        Ok((focus, result))
    }

    pub fn inspect(&self, req: &Inspection) -> Result<Value, String> {
        if req.summary_only && req.expect.is_empty() {
            return Err("summary_only requires named expectations in expect".into());
        }
        let (focus, result) = self.sample(req)?;
        let assessment = req.assess(&result);
        if req.summary_only {
            return Ok(json!({"selected":focus,"acceptance":req.summary(&result, &assessment)}));
        }
        Ok(
            json!({"cast":self.stage.cast,"sources":self.stage.sources,"fittings":self.stage.fittings,"selected":focus,"samples":result,"acceptance":assessment,
            "camera_units":"world, relative to target, right/up/forward","geometry":{"cards":self.world.cards.len(),
            "particles":self.world.surfels.iter().map(|s|s.point_count()).sum::<usize>(),"bricks":self.world.bricks.len()}}),
        )
    }
}
