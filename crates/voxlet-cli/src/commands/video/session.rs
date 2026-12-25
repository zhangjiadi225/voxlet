use super::{manifest, project, Manifest, MediaResult};
use image::RgbaImage;
use std::path::{Path, PathBuf};
use voxlet_compiler::media::storage::{local_path, read_json};
use voxlet_format::media::*;
use voxlet_gpu::media::{MediaBackdrop, MediaRenderer, DEFAULT_BUDGET_BYTES};
use voxlet_sim::media::{MediaFramePlan, MediaPacket, MediaSessionSim};

/// Keep the clock, original frame index and audio next to the IO-free simulation.
pub struct Session {
    pub root: PathBuf,
    pub sim: MediaSessionSim,
    pub frames: Vec<FrameStamp>,
    pub time_base: MediaTimeBase,
    pub audio: Option<AudioTrackSpec>,
    pub revision: u32,
    pub video: bool,
}

impl Session {
    pub fn open(path: &Path) -> MediaResult<Self> {
        let (kind, dir) = manifest(path).ok_or("expected a .vxvideo or .vxasset")?;
        let root = dir.to_owned();
        match kind {
            Manifest::Video => {
                let p = project(&root)?;
                Ok(Self {
                    root,
                    frames: p.frames.clone(),
                    time_base: p.time_base,
                    audio: p.audio.first().cloned(),
                    revision: p.revision,
                    video: true,
                    sim: MediaSessionSim::new(p)?,
                })
            }
            Manifest::Asset => {
                let a: MediaAsset = read_json(&local_path(&root, "asset.json")?)?;
                let (frames, time_base) = match &a.payload {
                    MediaPayload::Image(_) => (
                        vec![FrameStamp {
                            frame_id: 0,
                            pts: 0,
                            duration: 1,
                        }],
                        MediaTimeBase { num: 1, den: 1 },
                    ),
                    MediaPayload::Clip(clip) => (clip.frames.clone(), clip.time_base),
                };
                Ok(Self {
                    root,
                    frames,
                    time_base,
                    audio: None,
                    revision: a.revision,
                    video: false,
                    sim: MediaSessionSim::from_asset(a)?,
                })
            }
            Manifest::Library => Err("select an asset within the library".into()),
        }
    }

    pub fn renderer(&self) -> MediaResult<MediaRenderer> {
        let mut gpu = MediaRenderer::new_headless(DEFAULT_BUDGET_BYTES)?;
        gpu.set_timeline(self.revision as u64, self.time_base)?;
        Ok(gpu)
    }

    pub fn seek(&mut self, frame_id: u32) -> MediaResult<MediaFramePlan> {
        self.sim
            .apply_packet(MediaPacket::SeekMediaFrame { frame_id })?;
        Ok(self.sim.evaluate())
    }

    pub fn source(&self, id: u32) -> MediaResult<PathBuf> {
        Ok(local_path(
            &self.root,
            &format!("source/frames/f_{id:05}.png"),
        )?)
    }

    pub fn source_for_plan(&self, plan: &MediaFramePlan) -> MediaResult<Option<PathBuf>> {
        if plan.reconstruction_mode == ReconstructionMode::SourceReference
            || (plan.reconstruction_mode == ReconstructionMode::DenseParticleField
                && plan.layers.is_empty()
                && self.video)
        {
            Ok(Some(self.source(plan.frame_id)?))
        } else {
            Ok(None)
        }
    }

    pub fn draw_with_stats(
        &self,
        gpu: &mut MediaRenderer,
        plan: &MediaFramePlan,
        backdrop: MediaBackdrop,
    ) -> MediaResult<(RgbaImage, voxlet_gpu::media::MediaRenderStats)> {
        let source = self.source_for_plan(plan)?;
        let (data, stats) =
            gpu.render_plan_to_rgba8(&self.root, plan, source.as_deref(), backdrop)?;
        Ok((
            RgbaImage::from_raw(stats.width, stats.height, data)
                .ok_or("invalid frame dimensions")?,
            stats,
        ))
    }

    pub fn draw(
        &self,
        gpu: &mut MediaRenderer,
        plan: &MediaFramePlan,
        backdrop: MediaBackdrop,
    ) -> MediaResult<(RgbaImage, usize)> {
        let (img, stats) = self.draw_with_stats(gpu, plan, backdrop)?;
        Ok((img, stats.pool_peak_bytes))
    }
}
