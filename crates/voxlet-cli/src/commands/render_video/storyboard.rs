//! Standalone storyboard bindings. Interactive host packets keep their usual
//! target rules and the permissive playback path outside video export.

use super::VideoClock;
use voxlet_format::VoxletWorldBundle;
use voxlet_sim::{packet::HostPacket, PacketEffect, VoxletSimulation};

pub(super) fn apply(sim: &mut VoxletSimulation, mut packet: HostPacket) -> Result<(), String> {
    if let HostPacket::PlayActorClip { actor_id, .. }
    | HostPacket::PlayActorParticles { actor_id, .. }
    | HostPacket::SetAgentState { actor_id, .. }
    | HostPacket::SetSpeechBubble { actor_id, .. }
    | HostPacket::SetSocketPart { actor_id, .. }
    | HostPacket::SetEmotion { actor_id, .. } = &mut packet
    {
        // Resolve at dispatch, since a preceding morph can change the roster.
        let actors = &sim.bundle.actors;
        let first = actors.first().ok_or("no actors in this scene")?;
        if actor_id.is_empty() {
            actor_id.clone_from(&first.id);
        } else if actor_id != "*" && !actors.iter().any(|a| a.id == *actor_id) {
            // Some commands, including SetEmotion, have no execution receipt.
            return Err(format!("unknown actor '{actor_id}'"));
        }
    }
    apply_checked(sim, packet)
}

pub(super) fn apply_checked(sim: &mut VoxletSimulation, packet: HostPacket) -> Result<(), String> {
    for receipt in sim.try_apply_packet_with_receipt(packet)? {
        if let PacketEffect::Skipped { reason } | PacketEffect::Unresolved { reason } =
            receipt.effect
        {
            let target = receipt.actor_id.as_deref().unwrap_or("scene");
            return Err(format!("{target}: {reason}"));
        }
    }
    Ok(())
}

pub(super) fn destination(
    previous: &VoxletSimulation,
    bundle: VoxletWorldBundle,
    clock: VideoClock,
) -> VoxletSimulation {
    let mut next = VoxletSimulation::new(bundle);
    next.camera = previous.camera;
    next.night_blend = previous.night_blend;
    next.transparent_bg = previous.transparent_bg;
    next.parallax_strength = previous.parallax_strength;
    next.dof_strength = previous.dof_strength;
    next.sprite_lighting = previous.sprite_lighting;
    // The exact timeline owns the global clock. Each new world begins at
    // local time zero, as it does on a Studio morph.
    if clock == VideoClock::Legacy && previous.time_ms > 0 {
        next.reset_and_seek(previous.time_ms);
    }
    if let Some(preset) = next.bundle.camera_presets.first() {
        next.apply_packet(HostPacket::SelectPreset {
            id: preset.id.clone(),
        });
    }
    next
}
