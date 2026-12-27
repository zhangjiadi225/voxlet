//! Keep runtime placement separate from the authored scene until explicit export.
use voxlet_format::{ActorBehavior, SceneActorSpec, SurfaceMode, VoxletWorldBundle};
use voxlet_sim::{packet::HostPacket, spline::sample_environment_z, VoxletSimulation};

/// The existing spatial and diagnostic tools read placement from scene specs.
/// Borrow the session's scene exclusively for this view, saving only the five
/// coordinates per actor. The simulation and heavy geometry stay untouched.
pub(super) struct Framing<'a> {
    scene: &'a mut VoxletWorldBundle,
    original: Vec<([f32; 3], f32, f32)>,
}

impl<'a> Framing<'a> {
    pub(super) fn sample(scene: &'a mut VoxletWorldBundle, sim: &VoxletSimulation) -> Self {
        let mut view = Self {
            original: Vec::with_capacity(scene.actors.len()),
            scene,
        };
        for actor in &mut view.scene.actors {
            view.original
                .push((actor.initial_position, actor.initial_yaw, actor.scale));
            if let Some(placement) = sim.actor_transform(&actor.id) {
                (actor.initial_position, actor.initial_yaw, actor.scale) = placement;
            }
        }
        view
    }

    /// Only the original prefix is restored on drop. A newly appended actor
    /// retains the placement resolved against the sampled live anchors.
    pub(super) fn scene_for_append(&mut self) -> &mut VoxletWorldBundle {
        self.scene
    }

    pub(super) fn scene(&self) -> &VoxletWorldBundle {
        self.scene
    }
}

impl Drop for Framing<'_> {
    fn drop(&mut self) {
        for (actor, &placement) in self.scene.actors.iter_mut().zip(&self.original) {
            (actor.initial_position, actor.initial_yaw, actor.scale) = placement;
        }
    }
}

fn stationary_override(
    sim: &VoxletSimulation,
    actor: &SceneActorSpec,
) -> Option<([f32; 3], f32, f32)> {
    if !matches!(actor.behavior, ActorBehavior::Stationary { .. }) {
        return None;
    }
    let live = sim.actor_transform(&actor.id)?;
    // Compare with the actual reset placement. Untouched ground actors can
    // have a raw Z different from the height sampled by the scene loader.
    let [x, y, z] = actor.initial_position;
    let z = sample_environment_z(&sim.bundle.environment, x, y, z, actor.surface_mode);
    (live != ([x, y, z], actor.initial_yaw, actor.scale)).then_some(live)
}

/// Reconciliation detects changes by comparing *authored* values. If the
/// operator explicitly re-enters the same authored coordinate, that edit must
/// also clear the live override, without resetting any omitted coordinates.
pub(super) fn edit_override(
    sim: &mut VoxletSimulation,
    actor: &SceneActorSpec,
    position: Option<[f32; 3]>,
    yaw: Option<f32>,
    scale: Option<f32>,
) -> Result<(), String> {
    if !matches!(actor.behavior, ActorBehavior::Stationary { .. })
        || (position.is_none() && yaw.is_none() && scale.is_none())
    {
        return Ok(());
    }
    let Some((live_position, live_yaw, _)) = sim.actor_transform(&actor.id) else {
        return Ok(());
    };
    let position = position.map_or(live_position, |[x, y, z]| {
        [
            x,
            y,
            sample_environment_z(&sim.bundle.environment, x, y, z, actor.surface_mode),
        ]
    });
    // Even re-entering the current value cancels an unfinished move.
    sim.try_apply_packet(HostPacket::SetActorTransform {
        actor_id: actor.id.clone(),
        position,
        yaw: yaw.unwrap_or(live_yaw),
        scale,
        duration_ms: 0,
    })
}

pub(super) fn persist(sim: &VoxletSimulation, actor: &mut SceneActorSpec) {
    let Some((position, yaw, scale)) = stationary_override(sim, actor) else {
        return;
    };
    let [x, y, z] = position;
    // Retain buoyancy and ground tracking if the saved position will reload
    // unchanged. Otherwise the loader would silently discard the absolute Z.
    if sample_environment_z(&sim.bundle.environment, x, y, z, actor.surface_mode) != z {
        actor.surface_mode = SurfaceMode::Free3D;
    }
    if actor.surface_mode == SurfaceMode::Free3D || actor.initial_position[..2] != position[..2] {
        actor.initial_position = position;
    }
    actor.initial_yaw = yaw;
    actor.scale = scale;
}

pub(super) fn video_packet(sim: &VoxletSimulation, actor: &SceneActorSpec) -> Option<HostPacket> {
    let (position, yaw, scale) = stationary_override(sim, actor)?;
    // Apply after loading, just as in the live session. This also retains
    // water motion when a temporary placement overrides the sampled height.
    Some(HostPacket::SetActorTransform {
        actor_id: actor.id.clone(),
        position,
        yaw,
        scale: Some(scale),
        duration_ms: 0,
    })
}
