//! FFmpeg gets straight RGBA on stdin. The selected stamps, never the nominal
//! source frame rate, define the encoder clock and the matching WAV interval.
use super::{MediaResult, Session};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use voxlet_compiler::media::storage::{local_path, ScratchDir};
use voxlet_format::media::FrameStamp;

/// Compact constant-cadence runs. A balanced expression also handles long VFR
/// inputs without a linear parser stack or a command-line length limit.
fn pts_expression(stamps: &[FrameStamp]) -> String {
    fn tree(runs: &[(usize, i64, i64)]) -> String {
        if let [(n, pts, duration)] = runs {
            return format!("{pts}+(N-{n})*{duration}");
        }
        let mid = runs.len() / 2;
        format!(
            "if(lt(N,{}),{},{})",
            runs[mid].0,
            tree(&runs[..mid]),
            tree(&runs[mid..])
        )
    }
    let mut runs = Vec::new();
    for (i, stamp) in stamps.iter().enumerate() {
        let delta = stamps
            .get(i + 1)
            .map_or(stamp.duration, |next| next.pts - stamp.pts);
        if runs.last().is_none_or(|&(_, _, step)| step != delta) {
            runs.push((i, stamp.pts - stamps[0].pts, delta));
        }
    }
    tree(&runs)
}

pub(super) struct Encoder {
    child: Child,
    stage: ScratchDir,
    out: PathBuf,
}

impl Encoder {
    pub fn start(
        session: &Session,
        stamps: &[FrameStamp],
        [w, h]: [u32; 2],
        out: &Path,
    ) -> MediaResult<Self> {
        if !w.is_multiple_of(2) || !h.is_multiple_of(2) {
            return Err(
                "yuv420p needs even dimensions; choose PNG output to preserve an odd canvas".into(),
            );
        }
        let first = stamps[0].pts;
        let last = stamps.last().unwrap();
        let end = last.pts + last.duration;
        end.checked_sub(first).ok_or("timestamp range overflow")?;
        let tb = session.time_base;
        let (num, den) = (tb.num, tb.den);
        let tick_span = i128::from(num) * i128::from(last.duration);
        let mut cmd = Command::new("ffmpeg");
        cmd.args([
            "-nostdin",
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgba",
            "-video_size",
            &format!("{w}x{h}"),
            "-framerate",
            &format!("{den}/{tick_span}"),
            "-i",
            "pipe:0",
        ]);
        if let Some(track) = &session.audio {
            let rate = track.sample_rate;
            let offset = tb.sample_at(first - track.start_pts, rate)?;
            let stop = tb.sample_at(end - track.start_pts, rate)?;
            if stop > 0 && offset < i64::try_from(track.duration_samples)? {
                let path = local_path(&session.root, &track.rel_path)?;
                let audio = format!(
                    "atrim=start_sample={}:end_sample={stop},asetpts=PTS-STARTPTS,adelay={}S:all=1",
                    offset.max(0),
                    (-offset).max(0)
                );
                cmd.arg("-i").arg(path).args([
                    "-map", "0:v:0", "-map", "1:a:0", "-af", &audio, "-c:a", "aac",
                ]);
            }
        }
        let dir = out.parent().unwrap_or(Path::new("."));
        // Publish only a finished movie. A failed upload, readback or encoder
        // must not replace an earlier export with a partial file.
        let stage = ScratchDir::new(dir)?;
        let expr = format!("settb=expr={num}/{den},setpts='{}'", pts_expression(stamps));
        if expr.len() <= 16 * 1024 {
            cmd.args(["-vf", &expr]);
        } else {
            // Large VFR tables can exceed the platform command-line limit.
            let filter = stage.path().join("timestamps.txt");
            fs::write(&filter, expr)?;
            cmd.arg("-/filter:v").arg(filter);
        }
        let child = cmd
            .args([
                "-fps_mode",
                "passthrough",
                "-enc_time_base:v",
                &format!("{num}:{den}"),
                "-video_track_timescale",
                &den.to_string(),
                "-c:v",
                "libx264",
                "-bf",
                "0",
                "-crf",
                "16",
                "-pix_fmt",
                "yuv420p",
            ])
            .arg(stage.path().join("render.mp4"))
            .stdin(Stdio::piped())
            .spawn()?;
        Ok(Self {
            child,
            stage,
            out: out.to_owned(),
        })
    }

    pub fn write(&mut self, rgba: &[u8]) -> MediaResult<()> {
        self.child
            .stdin
            .as_mut()
            .ok_or("FFmpeg stdin closed")?
            .write_all(rgba)?;
        Ok(())
    }

    pub fn finish(mut self) -> MediaResult<()> {
        let status = self.child.wait()?;
        if !status.success() {
            return Err(format!("FFmpeg exited with {status}").into());
        }
        fs::rename(self.stage.path().join("render.mp4"), &self.out)?;
        Ok(())
    }
}

impl Drop for Encoder {
    fn drop(&mut self) {
        drop(self.child.stdin.take());
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::RgbaImage;
    use voxlet_compiler::pipelines::video::{ingest_frames_as_video_project, IngestOptions};
    use voxlet_format::media::{AudioTrackSpec, MediaTimeBase};

    #[test]
    fn irregular_stamps_and_trimmed_audio_survive_mux() {
        if ["ffmpeg", "ffprobe"]
            .iter()
            .any(|bin| Command::new(bin).arg("-version").output().is_err())
        {
            eprintln!("skipping mux test: FFmpeg unavailable");
            return;
        }
        let root = std::env::temp_dir().join(format!("voxlet-mux-{}.vxvideo", std::process::id()));
        let img = RgbaImage::new(16, 16);
        ingest_frames_as_video_project(
            &[img.clone(), img.clone(), img.clone(), img.clone()],
            &root,
            MediaTimeBase { num: 1, den: 90000 },
            &IngestOptions::default(),
        )
        .unwrap();
        let mut session = Session::open(&root).unwrap();
        let wav = root.join("audio.wav");
        assert!(Command::new("ffmpeg")
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "anullsrc=r=48000:cl=mono",
                "-t",
                "1"
            ])
            .arg(&wav)
            .status()
            .unwrap()
            .success());
        session.audio = Some(AudioTrackSpec {
            id: "master".into(),
            rel_path: "audio.wav".into(),
            sample_rate: 48000,
            channels: 1,
            start_pts: 30,
            duration_samples: 48000,
        });
        let stamps =
            [(9000, 3003), (12003, 4500), (16503, 5999), (22502, 3003)].map(|(pts, duration)| {
                FrameStamp {
                    frame_id: 0,
                    pts,
                    duration,
                }
            });
        let out = root.join("trim.mp4");
        let mut encoder = Encoder::start(&session, &stamps, [16, 16], &out).unwrap();
        for _ in stamps {
            encoder.write(&img).unwrap();
        }
        encoder.finish().unwrap();
        let res = Command::new("ffprobe")
            .args([
                "-v",
                "error",
                "-of",
                "json",
                "-show_entries",
                "stream=codec_type,time_base,duration:packet=pts,duration,stream_index",
            ])
            .arg(out)
            .output()
            .unwrap();
        let report: serde_json::Value = serde_json::from_slice(&res.stdout).unwrap();
        fs::remove_dir_all(&root).unwrap();
        assert_eq!(report["streams"][0]["time_base"], "1/90000");
        let video: Vec<_> = report["packets"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|p| p["stream_index"] == 0)
            .collect();
        assert_eq!(video.len(), stamps.len());
        for (packet, stamp) in video.iter().zip(stamps) {
            assert_eq!(packet["pts"], stamp.pts - stamps[0].pts);
            assert_eq!(packet["duration"], stamp.duration);
        }
        let audio = &report["streams"][1];
        assert_eq!(audio["codec_type"], "audio");
        assert!(
            (audio["duration"].as_str().unwrap().parse::<f64>().unwrap() - 16505. / 90000.).abs()
                < 0.002
        );
    }
}
