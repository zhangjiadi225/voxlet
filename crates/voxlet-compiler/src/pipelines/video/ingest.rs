use super::detect_shots_from_frames;
use crate::media::storage::*;
use crate::media::validate::check_project;
use image::RgbaImage;
use serde::Deserialize;
use std::fs;
use std::io;
use std::path::Path;
use std::process::Command;
use voxlet_format::media::*;

#[derive(Clone, Debug)]
pub struct IngestOptions {
    pub id: String,
    pub max_frames: Option<u32>,
    pub shot_threshold: f32,
}

impl Default for IngestOptions {
    fn default() -> Self {
        Self {
            id: "video".into(),
            max_frames: None,
            shot_threshold: 0.45,
        }
    }
}

#[derive(Debug, Deserialize)]
struct Stream {
    codec_type: String,
    width: Option<u32>,
    height: Option<u32>,
    time_base: String,
    r_frame_rate: Option<String>,
    avg_frame_rate: Option<String>,
    color_transfer: Option<String>,
    start_pts: Option<i64>,
    duration_ts: Option<i64>,
    sample_rate: Option<String>,
    channels: Option<u16>,
}

#[derive(Deserialize)]
struct ProbeFrame {
    pts: Option<i64>,
    best_effort_timestamp: Option<i64>,
    duration: Option<i64>,
    pkt_duration: Option<i64>,
}

#[derive(Deserialize)]
struct Probe {
    #[serde(default)]
    streams: Vec<Stream>,
    #[serde(default)]
    frames: Vec<ProbeFrame>,
}

fn ratio(raw: &str) -> io::Result<MediaTimeBase> {
    let (n, d) = raw
        .split_once('/')
        .ok_or_else(|| invalid("invalid stream rational"))?;
    let tb = MediaTimeBase {
        num: n.parse().map_err(|_| invalid("invalid numerator"))?,
        den: d.parse().map_err(|_| invalid("invalid denominator"))?,
    };
    tb.validate().map_err(invalid)?;
    Ok(tb)
}

fn rate(raw: Option<&str>) -> io::Result<Option<[u32; 2]>> {
    match raw {
        None | Some("0/0" | "0/1") => Ok(None),
        Some(v) => ratio(v).map(|r| Some([r.num, r.den])),
    }
}

fn run(cmd: &mut Command) -> io::Result<Vec<u8>> {
    let out = cmd.output()?;
    if !out.status.success() {
        return Err(invalid(format!(
            "{:?} failed: {}",
            cmd.get_program(),
            String::from_utf8_lossy(&out.stderr)
        )));
    }
    Ok(out.stdout)
}

fn probe(path: &Path, frames: bool) -> io::Result<Probe> {
    let mut cmd = Command::new("ffprobe");
    cmd.args(["-v", "error", "-of", "json"]);
    if frames {
        cmd.args([
            "-select_streams",
            "v:0",
            "-show_frames",
            "-show_entries",
            "frame=pts,best_effort_timestamp,duration,pkt_duration",
        ]);
    } else {
        cmd.args(["-show_streams","-show_entries","stream=codec_type,width,height,time_base,r_frame_rate,avg_frame_rate,color_transfer,start_pts,duration_ts,sample_rate,channels"]);
    }
    Ok(serde_json::from_slice(&run(cmd.arg(path))?)?)
}

fn stamps(stream: &Stream, frames: &[ProbeFrame], cap: Option<u32>) -> io::Result<Vec<FrameStamp>> {
    let pts = |f: &ProbeFrame| f.pts.or(f.best_effort_timestamp);
    let mut result = Vec::new();
    for (i, f) in frames
        .iter()
        .take(cap.map_or(usize::MAX, |n| n as usize))
        .enumerate()
    {
        let start = pts(f).ok_or_else(|| invalid(format!("missing PTS for frame {i}")))?;
        let duration = f
            .duration
            .filter(|n| *n > 0)
            .or(f.pkt_duration.filter(|n| *n > 0))
            .or_else(|| {
                let end = if let Some(next) = frames.get(i + 1) {
                    pts(next)?
                } else {
                    stream
                        .start_pts
                        .or(pts(&frames[0]))?
                        .checked_add(stream.duration_ts?)?
                };
                end.checked_sub(start)
            })
            .ok_or_else(|| invalid(format!("missing duration for frame {i}")))?;
        result.push(FrameStamp {
            frame_id: i.try_into().map_err(|_| invalid("too many frames"))?,
            pts: start,
            duration,
        });
    }
    validate_frames(&result).map_err(invalid)?;
    Ok(result)
}

fn ffmpeg(path: &Path) -> Command {
    let mut cmd = Command::new("ffmpeg");
    cmd.args(["-nostdin", "-v", "error", "-noautorotate", "-i"])
        .arg(path);
    cmd
}

/// Clip decoded PCM at sample boundaries and keep its stream offset in video ticks.
fn extract_audio(
    path: &Path,
    dir: &Path,
    streams: &[Stream],
    tb: MediaTimeBase,
    first: i64,
    end: i64,
) -> io::Result<Vec<AudioTrackSpec>> {
    let mut audio = Vec::new();
    for (i, s) in streams
        .iter()
        .filter(|s| s.codec_type == "audio")
        .enumerate()
    {
        let sample_rate = s
            .sample_rate
            .as_deref()
            .and_then(|v| v.parse::<u32>().ok())
            .filter(|r| *r > 0)
            .ok_or_else(|| invalid("invalid sample rate"))?;
        let channels = s.channels.ok_or_else(|| invalid("missing channel count"))?;
        let source_tb = ratio(&s.time_base)?;
        let offset = source_tb
            .rescale(s.start_pts.unwrap_or(0), tb)
            .map_err(invalid)?;
        let start_pts = offset.max(first);
        if start_pts >= end {
            continue;
        }
        let from = tb
            .sample_at(
                start_pts
                    .checked_sub(offset)
                    .ok_or_else(|| invalid("audio offset overflow"))?,
                sample_rate,
            )
            .map_err(invalid)?;
        let length = tb
            .sample_at(end - start_pts, sample_rate)
            .map_err(invalid)?;
        if length == 0 {
            continue;
        }
        let to = from
            .checked_add(length)
            .ok_or_else(|| invalid("audio duration overflow"))?;
        let id = if i == 0 {
            "master".to_owned()
        } else {
            format!("track_{i}")
        };
        let rel_path = format!("source/audio/{id}.wav");
        let wav = dir.join(&rel_path);
        fs::create_dir_all(dir.join("source/audio"))?;
        run(ffmpeg(path)
            .args([
                "-map",
                &format!("0:a:{i}"),
                "-af",
                &format!("atrim=start_sample={from}:end_sample={to}"),
                "-c:a",
                "pcm_s32le",
                "-rf64",
                "auto",
            ])
            .arg(&wav))?;
        let decoded = probe(&wav, false)?
            .streams
            .into_iter()
            .next()
            .ok_or_else(|| invalid("missing WAV stream"))?;
        let Some(n) = decoded.duration_ts else {
            // A stream ending before the first video frame has no overlapping samples.
            if s.duration_ts.is_some_and(|d| {
                source_tb
                    .sample_at(d, sample_rate)
                    .is_ok_and(|total| total <= from)
            }) {
                fs::remove_file(&wav)?;
                continue;
            }
            return Err(invalid("unknown WAV duration"));
        };
        let samples = ratio(&decoded.time_base)?
            .sample_at(n, sample_rate)
            .map_err(invalid)?;
        if samples <= 0 || samples > length {
            return Err(invalid("decoded WAV out of bounds"));
        }
        audio.push(AudioTrackSpec {
            id,
            rel_path,
            sample_rate,
            channels,
            start_pts,
            duration_samples: samples as u64,
        });
    }
    Ok(audio)
}

fn finish(
    tmp: ScratchDir,
    out: &Path,
    opts: &IngestOptions,
    mut source: SourceMediaMeta,
    frames: Vec<FrameStamp>,
    audio: Vec<AudioTrackSpec>,
) -> io::Result<VideoProject> {
    validate_frames(&frames).map_err(invalid)?;
    let last = frames.last().unwrap();
    let span = (last.pts + last.duration)
        .checked_sub(frames[0].pts)
        .ok_or_else(|| invalid("timeline overflow"))?;
    source.duration_us = source.time_base.frame_time_us(span).map_err(invalid)?;
    source.frame_count = frames
        .len()
        .try_into()
        .map_err(|_| invalid("too many frames"))?;
    source.audio_tracks = audio.len() as u32;
    let frames_dir = tmp.0.join("source/frames");
    let shots = detect_shots_from_frames(&frames_dir, source.frame_count, opts.shot_threshold)?;
    let canvas = [source.width, source.height];
    check_image(&frames_dir.join("f_00000.png"), canvas)?;
    let project = VideoProject {
        schema_version: MEDIA_SCHEMA_VERSION,
        id: opts.id.clone(),
        revision: 1,
        canvas,
        time_base: source.time_base,
        source,
        frames,
        audio,
        shots,
        annotations: vec![],
        layers: vec![],
        edits: vec![],
        correction_mode: None,
    };
    check_project(&project)?;
    write_json(&tmp.0.join("source/media.json"), &project.source)?;
    write_json(&tmp.0.join("source/frame-index.json"), &project.frames)?;
    write_json(&tmp.0.join("project.json"), &project)?;
    tmp.publish(out)?;
    Ok(project)
}

pub fn ingest_video_project(
    video_path: &Path,
    out_project_dir: &Path,
    opts: &IngestOptions,
) -> io::Result<VideoProject> {
    check_id(&opts.id)?;
    let path = video_path.canonicalize()?;
    let streams = probe(&path, false)?.streams;
    let video = streams
        .iter()
        .find(|s| s.codec_type == "video")
        .ok_or_else(|| invalid("missing video stream"))?;
    let time_base = ratio(&video.time_base)?;
    let frames = stamps(video, &probe(&path, true)?.frames, opts.max_frames)?;
    let source = SourceMediaMeta {
        src_path: video_path.to_string_lossy().into_owned(),
        width: video.width.ok_or_else(|| invalid("missing width"))?,
        height: video.height.ok_or_else(|| invalid("missing height"))?,
        time_base,
        frame_count: 0,
        duration_us: 0,
        audio_tracks: 0,
        color_space: if video.color_transfer.as_deref() == Some("bt709") {
            ColorSpaceTag::Bt709
        } else {
            ColorSpaceTag::Srgb
        },
        r_frame_rate: rate(video.r_frame_rate.as_deref())?,
        avg_frame_rate: rate(video.avg_frame_rate.as_deref())?,
    };
    let tmp = ScratchDir::new(out_project_dir.parent().unwrap_or(Path::new(".")))?;
    let dir = tmp.0.canonicalize()?;
    let dest = dir.join("source/frames");
    fs::create_dir_all(&dest)?;
    let mut cmd = ffmpeg(&path);
    cmd.args([
        "-map",
        "0:v:0",
        "-fps_mode",
        "passthrough",
        "-pix_fmt",
        "rgba",
        "-start_number",
        "0",
    ]);
    if let Some(cap) = opts.max_frames {
        cmd.args(["-frames:v", &cap.to_string()]);
    }
    run(cmd.arg(dest.join("f_%05d.png")))?;
    if fs::read_dir(&dest)?.count() != frames.len() {
        return Err(invalid("decoded frame count differs from probe"));
    }
    let last = frames.last().unwrap();
    let end = last.pts + last.duration;
    end.checked_sub(frames[0].pts)
        .ok_or_else(|| invalid("timeline overflow"))?;
    let audio = extract_audio(&path, &dir, &streams, time_base, frames[0].pts, end)?;
    finish(tmp, out_project_dir, opts, source, frames, audio)
}

/// Deterministic, one tick per source image. No tools, codecs or video fixtures required.
pub fn ingest_frames_as_video_project(
    images: &[RgbaImage],
    out_project_dir: &Path,
    time_base: MediaTimeBase,
    opts: &IngestOptions,
) -> io::Result<VideoProject> {
    check_id(&opts.id)?;
    time_base.validate().map_err(invalid)?;
    let n = images
        .len()
        .min(opts.max_frames.map_or(usize::MAX, |v| v as usize));
    if n == 0 || n > u32::MAX as usize {
        return Err(invalid("invalid frame count"));
    }
    let (width, height) = images[0].dimensions();
    let tmp = ScratchDir::new(out_project_dir.parent().unwrap_or(Path::new(".")))?;
    let mut frames = Vec::with_capacity(n);
    for (i, img) in images[..n].iter().enumerate() {
        if img.dimensions() != (width, height) {
            return Err(invalid("inconsistent frame size"));
        }
        save_rgba8(&tmp.0.join(format!("source/frames/f_{i:05}.png")), img)?;
        frames.push(FrameStamp {
            frame_id: i as u32,
            pts: i as i64,
            duration: 1,
        });
    }
    let rate = Some([time_base.den, time_base.num]);
    let source = SourceMediaMeta {
        src_path: "source/frames".into(),
        width,
        height,
        time_base,
        frame_count: 0,
        duration_us: 0,
        audio_tracks: 0,
        color_space: ColorSpaceTag::Srgb,
        r_frame_rate: rate,
        avg_frame_rate: rate,
    };
    finish(tmp, out_project_dir, opts, source, frames, vec![])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn probe_preserves_nonzero_vfr_pts_and_clips_only_on_request() {
        let input: Probe = serde_json::from_str(r#"{
            "streams":[{"codec_type":"video","time_base":"1/90000","r_frame_rate":"30000/1001","avg_frame_rate":"24000/1001","start_pts":-100,"duration_ts":10000}],
            "frames":[{"pts":-100,"duration":3003},{"pts":2903},{"best_effort_timestamp":7900}]
        }"#).unwrap();
        let stream = &input.streams[0];
        let all = stamps(stream, &input.frames, None).unwrap();
        assert_eq!(
            all.iter().map(|f| (f.pts, f.duration)).collect::<Vec<_>>(),
            [(-100, 3003), (2903, 4997), (7900, 2000)]
        );
        assert_eq!(stamps(stream, &input.frames, Some(2)).unwrap(), all[..2]);
        assert_eq!(
            rate(stream.r_frame_rate.as_deref()).unwrap(),
            Some([30000, 1001])
        );
        assert_eq!(
            rate(stream.avg_frame_rate.as_deref()).unwrap(),
            Some([24000, 1001])
        );
    }
}
