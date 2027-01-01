use super::{binding::Pin, Camera, Observation, Part};
use crate::playback::particle::evaluate_part;
use glam::Vec3;
use voxlet_format::VoxletWorldBundle;
use voxlet_sim::observation::{ActorPose, ObservedFrame};

impl Part<'_> {
    fn missing(&self, output: &mut Observation, why: &'static str) {
        output.branch.push(format!("{}:{why}", self.bone));
        for (id, _) in &self.pins {
            output.absent(id, why);
        }
    }

    pub(super) fn sample(
        &self,
        world: &VoxletWorldBundle,
        frame: &ObservedFrame,
        pose: &ActorPose,
        camera: Option<&Camera>,
        output: &mut Observation,
    ) -> Result<(), String> {
        // A hidden parent's transform can still drive visible children. Only
        // apply its missing status to this part's own markers.
        if self.inactive {
            self.missing(output, "unequipped");
            return Ok(());
        }
        if pose.hidden_bones.contains(&self.bone) {
            self.missing(output, "hidden");
            return Ok(());
        }
        let bone = pose.bones.get(self.bone).ok_or("missing evaluated bone")?;
        if !bone.is_finite() || !bone.inverse().is_finite() {
            self.missing(output, "singular_bone");
            return Ok(());
        }
        let draw = if let Some(map) = self.surface {
            let part = evaluate_part(world, map, frame, pose, &self.name)?;
            if map.surfel_id.is_none() && !map.patches.is_empty() {
                self.missing(output, "missing_surface_asset");
                return Ok(());
            }
            if part.draw.is_none() && map.surfel_id.is_some() {
                self.missing(output, "missing_surface_draw");
                return Ok(());
            }
            // A joint without any surface is a valid kinematic control point.
            output.branch.push(format!(
                "{}:{}",
                self.bone,
                if part.draw.is_some() {
                    "surface"
                } else {
                    "joint"
                }
            ));
            if let Some(surface) = &part.draw {
                for &i in &self.position_targets {
                    let weight = surface.morph_weights.get(i).copied().unwrap_or_default();
                    if !weight.is_finite() {
                        return Err("non-finite pose weight".into());
                    }
                    // Match SurfelAsset::eval_local_morphed's hard activation
                    // threshold. An infinitesimal crossing is not a derivative.
                    if weight > 1e-6 {
                        output.branch.push(format!("{}:morph:{i}", self.bone));
                        let target = surface
                            .asset
                            .morph_table
                            .as_ref()
                            .and_then(|t| t.targets.get(i))
                            .ok_or("missing position target")?;
                        output
                            .active_position_morphs
                            .entry(self.name.clone())
                            .or_default()
                            .insert(target.name.clone(), weight.min(1.));
                    }
                }
            }
            part.draw
        } else {
            let layers = frame
                .frame
                .layer_instances
                .get(pose.layers.clone())
                .ok_or("invalid live layer range")?;
            let find = |index| {
                layers
                    .iter()
                    .find(|l| l.actor_index == pose.actor_index && l.bone_index == index)
            };
            let Some(layer) = find(self.bone) else {
                self.missing(output, "missing_layer_draw");
                return Ok(());
            };
            if layer.mask_only {
                self.missing(output, "mask_only");
                return Ok(());
            }
            if let Some(mask) = layer.mask_bone {
                let Some(mask) = find(usize::from(mask)) else {
                    self.missing(output, "missing_mask_draw");
                    return Ok(());
                };
                output
                    .branch
                    .push(format!("{}:mask:{}", mask.bone_index, mask.frame));
            }
            output
                .branch
                .push(format!("{}:layer:{}", self.bone, layer.frame));
            None
        };
        for (id, pin) in &self.pins {
            let world_point = match pin {
                Pin::Joint(offset) => bone.transform_point3(*offset),
                Pin::Particle(index) => {
                    let Some(draw) = &draw else {
                        output.absent(id, "missing_surface_asset");
                        continue;
                    };
                    // Evaluate sparse morphs first. The same packed influences
                    // and inverse binds used by the draw then map to world.
                    let (local, transform) = draw.local_and_matrix(*index)?;
                    transform.transform_point3(local)
                }
                Pin::Missing => {
                    output.absent(id, "particle_absent_or_erased");
                    continue;
                }
            };
            output.record(id, world_point, camera);
        }
        Ok(())
    }
}

impl Observation {
    fn absent(&mut self, id: &str, reason: &'static str) {
        self.missing.insert(id.to_owned(), reason);
        self.points.insert(id.to_owned(), None);
    }

    fn record(&mut self, id: &str, position: Vec3, camera: Option<&Camera>) {
        if !position.is_finite() {
            self.absent(id, "non_finite_position");
            return;
        }
        let mut p = position.as_dvec3();
        if let Some(camera) = camera {
            let xy = camera.projection.project(p);
            if !xy.is_finite() {
                self.absent(id, "non_finite_projection");
                return;
            }
            if xy.x < 0.
                || xy.y < 0.
                || xy.x >= f64::from(camera.size[0])
                || xy.y >= f64::from(camera.size[1])
            {
                self.outside_canvas.push(id.to_owned());
            }
            p = xy.extend(0.);
        }
        self.points.insert(id.to_owned(), Some(p.to_array()));
    }
}
