//! Preserve runtime state across edits which add assets or change actor membership.
//! Existing rig definitions, cues, splines and actor identities stay stable.
use super::VoxletSimulation;
use voxlet_format::VoxletWorldBundle;

impl VoxletSimulation {
    /// Use for additive imports, placing/removing actors and updating initial
    /// transforms. Loading a different scene still requires a fresh simulation.
    pub fn reconcile_members(&mut self, bundle: VoxletWorldBundle) {
        let mut next = Self::new(bundle);
        for i in 0..next.bundle.actors.len() {
            let spec = &next.bundle.actors[i];
            let Some(&j) = self.actor_lookup.get(&spec.id) else {
                continue;
            };
            let old = &self.bundle.actors[j];
            if spec.rig_id != old.rig_id {
                continue;
            }
            let state = &mut next.actors[i];
            let mut preserved = self.actors[j].clone();
            preserved.spec_idx = i;
            preserved.visual_radius = state.visual_radius;
            preserved.visual_overrides = std::mem::take(&mut state.visual_overrides);
            if old.initial_position != spec.initial_position {
                preserved.position = state.position;
            }
            if old.initial_yaw != spec.initial_yaw {
                preserved.yaw = state.yaw;
            }
            *state = preserved;
            next.agent_states[i] = self.agent_states[j].clone();
            let id = spec.id.clone();
            for socket in self.actor_sockets(&id).into_iter().filter(|s| s.explicit) {
                next.apply_packet(crate::packet::HostPacket::SetSocketPart {
                    actor_id: id.clone(),
                    socket_id: socket.id,
                    part_id: socket.active_part_id,
                });
            }
        }
        self.speech_bubbles
            .retain(|b| next.actor_lookup.contains_key(&b.actor_id));
        self.bundle = next.bundle;
        self.brick_lookup = next.brick_lookup;
        self.card_lookup = next.card_lookup;
        self.surfel_lookup = next.surfel_lookup;
        self.weight_ramps = next.weight_ramps;
        self.rig_lookup = next.rig_lookup;
        self.compiled_rigs = next.compiled_rigs;
        self.spline_lookup = next.spline_lookup;
        self.actor_lookup = next.actor_lookup;
        self.actors = next.actors;
        self.bone_previews.clear();
        self.socket_parts = next.socket_parts;
        self.socket_explicit = next.socket_explicit;
        self.agent_states = next.agent_states;
    }
}
