//! The actor owns its cue. The draw ranges belong to a single resolved view.
use crate::{observation::ActorPose, ActorRuntime, PacketEffect, Reporter, VoxletSimulation};
use std::ops::Range;
use voxlet_format::ParticleMotion;

#[derive(Debug, Clone, Copy, serde::Serialize)]
pub struct ActorParticleSample {
    pub motion: ParticleMotion,
    pub progress: f32,
    pub held: bool,
}

impl ActorRuntime {
    pub(super) fn particle_sample(&self, now: u64) -> Option<ActorParticleSample> {
        let (motion, clock) = self.particle_motion?;
        Some(ActorParticleSample {
            motion,
            progress: clock.sample(now)?,
            held: matches!(clock, Clock::Manual(_)),
        })
    }
}

#[derive(Debug, Clone)]
pub struct ActorParticleFrame {
    pub actor_index: usize,
    pub motion: ParticleMotion,
    pub progress: f32,
    pub cards: Range<usize>,
    pub bricks: Range<usize>,
    pub surfels: Range<usize>,
    pub layers: Range<usize>,
}

impl ActorParticleFrame {
    /// Resolve the draw ranges in another view of the same roster revision.
    /// Poses must be ordered by actor index. A missing actor has no visible cue.
    pub fn rebind(&mut self, actors: &[ActorPose]) -> bool {
        // A view driver can add or remove draws before this actor.
        let Ok(i) = actors.binary_search_by_key(&self.actor_index, |a| a.actor_index) else {
            return false;
        };
        let actor = &actors[i];
        self.cards = actor.cards.clone();
        self.bricks = actor.bricks.clone();
        self.surfels = actor.surfels.clone();
        self.layers = actor.layers.clone();
        true
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Clock {
    Scene { start: u64, duration: u32 },
    Manual(f32),
}

impl Clock {
    pub(crate) fn validate(self) -> Result<(), String> {
        match self {
            Self::Scene { duration: 0, .. } => Err("duration_ms must be positive".into()),
            Self::Manual(p) if !(0.0..=1.0).contains(&p) => Err("progress must be in 0..1".into()),
            _ => Ok(()),
        }
    }

    fn sample(self, now: u64) -> Option<f32> {
        match self {
            Self::Scene { start, duration } => {
                let elapsed = now.checked_sub(start)?;
                if elapsed >= u64::from(duration) {
                    return None;
                }
                Some(elapsed as f32 / duration as f32)
            }
            Self::Manual(p) => Some(p),
        }
    }
}

impl VoxletSimulation {
    pub(crate) fn set_particle_motion(
        &mut self,
        actor_id: &str,
        motion: ParticleMotion,
        clock: Clock,
        report: &mut Reporter<'_>,
    ) -> Result<(), String> {
        clock.validate()?;
        let targets = self.actor_targets(actor_id);
        if targets.is_empty() {
            report.missing(actor_id);
        }
        // Both endpoints use the original draw path. An explicit endpoint
        // cancels even a timed cue, so a later seek cannot resurrect it.
        let cue = match clock {
            Clock::Manual(0. | 1.) => None,
            _ => Some((motion, clock)),
        };
        for i in targets {
            let old = std::mem::replace(&mut self.actors[i].particle_motion, cue);
            report.actor(&self.bundle.actors[i].id, PacketEffect::changed(old != cue));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{agent_rt::tests::make_test_bundle, packet::HostPacket};

    fn hold(actor: &str, progress: f32) -> HostPacket {
        HostPacket::SetActorParticles {
            actor_id: actor.into(),
            motion: ParticleMotion::Transit,
            progress,
        }
    }

    #[test]
    fn scene_clock_can_revisit_a_finished_cycle_until_a_manual_clear() {
        let mut sim = VoxletSimulation::new(make_test_bundle());
        let seek = |time_ms| HostPacket::SeekTimeline {
            time_ms,
            group: None,
        };
        sim.try_apply_packet(seek(100)).unwrap();
        sim.try_apply_packet(HostPacket::PlayActorParticles {
            actor_id: "pet_0".into(),
            motion: ParticleMotion::Eclipse,
            duration_ms: 800,
        })
        .unwrap();
        assert!(sim.step(0.).actor_particles.is_empty());
        sim.try_apply_packet(HostPacket::SetPaused { paused: true })
            .unwrap();
        sim.try_apply_packet(seek(300)).unwrap();
        assert_eq!(sim.step(80.).actor_particles[0].progress, 0.25);
        for time in [900, 0] {
            sim.try_apply_packet(seek(time)).unwrap();
            assert!(sim.step(0.).actor_particles.is_empty());
        }
        sim.try_apply_packet(seek(500)).unwrap();
        assert_eq!(sim.step(0.).actor_particles[0].progress, 0.5);
        let sample = sim
            .actor_playback("pet_0")
            .unwrap()
            .actor_particles
            .unwrap();
        assert!(!sample.held);
        assert_eq!(sample.progress, 0.5);
        sim.try_apply_packet(hold("pet_0", 1.)).unwrap();
        sim.try_apply_packet(seek(700)).unwrap();
        assert!(sim.step(0.).actor_particles.is_empty());
    }

    #[test]
    fn holds_belong_to_instances_and_invalid_edits_are_atomic() {
        let mut sim = VoxletSimulation::new(make_test_bundle());
        let spawn = |id: &str| HostPacket::SpawnActor {
            actor_id: id.into(),
            template_id: "pet_0".into(),
            position: [2., 0., 0.],
            yaw: 0.,
        };
        sim.try_apply_packet(spawn("other")).unwrap();
        let receipts = sim.try_apply_packet_with_receipt(hold("*", 0.4)).unwrap();
        assert_eq!(receipts.len(), 2);
        assert!(receipts.iter().all(|r| r.effect == PacketEffect::Changed));
        for invalid in [
            hold("*", f32::NAN),
            hold("*", 1.01),
            HostPacket::PlayActorParticles {
                actor_id: "*".into(),
                motion: ParticleMotion::Sand,
                duration_ms: 0,
            },
        ] {
            assert!(sim.validate_packet(&invalid).is_err());
            assert!(sim.try_apply_packet(invalid).is_err());
        }
        sim.try_apply_packet(hold("pet_0", 0.)).unwrap();
        let frame = sim.step(100.);
        assert_eq!(frame.actor_particles.len(), 1);
        let held = &frame.actor_particles[0];
        assert!(
            sim.actor_playback("other")
                .unwrap()
                .actor_particles
                .unwrap()
                .held
        );
        assert_eq!(
            (held.actor_index, held.motion, held.progress),
            (1, ParticleMotion::Transit, 0.4)
        );
        sim.try_apply_packet(HostPacket::DespawnActor {
            actor_id: "other".into(),
        })
        .unwrap();
        sim.try_apply_packet(spawn("other")).unwrap();
        assert!(sim.step(0.).actor_particles.is_empty());
    }
}
