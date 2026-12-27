//! Read-only observations of a live pose or independent replays of the loaded world.

use super::{placement::Framing, tool_error, tool_png_ok, McpSession};
use crate::commands::render_qa::{diagnostic_sheet, draw_badge_label, draw_world_overlay_on_view};
use image::{codecs::png::PngEncoder, ExtendedColorType, ImageEncoder, RgbaImage};
use serde::Deserialize;
use serde_json::{json, Value};
use voxlet_authoring::playback::Replay;
use voxlet_compiler::inspect_world_bundle;
use voxlet_format::VoxletWorldBundle;
use voxlet_gpu::VoxletGpuRenderer;
use voxlet_sim::{
    observation::{ObservedFrame, ReplayCamera},
    CameraState, ViewSpec, VoxletSimulation,
};

pub(super) const MAX_REPLAY_MS: u32 = Replay::MAX_TIME_MS;

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Request {
    width: Option<u32>,
    height: Option<u32>,
    upscale: Option<u32>,
    night_blend: Option<f32>,
    time_ms: Option<u32>,
    timestamps_ms: Option<Vec<u32>>,
    diag_views: bool,
    overlay_grid: bool,
}

impl Request {
    fn parse(args: &Value, live: &VoxletSimulation) -> Result<Self, String> {
        if args
            .as_object()
            .is_some_and(|fields| fields.values().any(Value::is_null))
        {
            return Err("omit unused render arguments instead of passing null".into());
        }
        let request: Self = serde_json::from_value(args.clone()).map_err(|e| e.to_string())?;
        if let Some(times) = &request.timestamps_ms {
            if !(2..=8).contains(&times.len()) || request.time_ms.is_some() || request.diag_views {
                return Err(
                    "timestamps_ms needs 2 to 8 timestamps without time_ms or diag_views".into(),
                );
            }
        }
        if request
            .night_blend
            .is_some_and(|v| !(0.0..=1.0).contains(&v))
        {
            return Err("night_blend must be in 0..1".into());
        }
        if request
            .time_ms
            .iter()
            .chain(request.timestamps_ms.iter().flatten())
            .any(|t| *t > MAX_REPLAY_MS)
        {
            return Err(format!("replay exceeds {MAX_REPLAY_MS} ms"));
        }
        if request.replaying() && live.has_pose_preview() {
            return Err("cannot replay a temporary bone or view preview at other times. Only the current pose is available. Omit time_ms and timestamps_ms to inspect it without clearing the preview.".into());
        }
        Ok(request)
    }

    fn replaying(&self) -> bool {
        self.time_ms.is_some() || self.timestamps_ms.is_some()
    }
}

/// Each panel starts from the same clock origin, even for repeated or reverse
/// timestamps. A partial final tick on one panel cannot affect the next panel.
fn with_sample<T>(
    live: &VoxletSimulation,
    time: Option<u32>,
    inspect: impl FnOnce(&VoxletSimulation, &ObservedFrame) -> Result<T, String>,
) -> Result<T, String> {
    let Some(time) = time else {
        return inspect(live, &live.peek_world());
    };
    let mut replay = Replay::new(&live.bundle);
    replay.sim.camera = live.camera;
    replay.sim.tour_playing = false;
    for (actor, clip) in live.clip_overrides() {
        replay.play(actor, clip)?;
    }
    let base = replay.at(time)?;
    inspect(&replay.sim, &base)
}

pub(super) fn call_render_view(session: &mut McpSession, args: &Value) -> Value {
    let (Some(bundle), Some(live)) = (&mut session.bundle, &session.sim) else {
        return tool_error("no active scene loaded (call voxlet_load_scene first)");
    };
    let request = match Request::parse(args, live) {
        Ok(request) => request,
        Err(error) => return tool_error(error),
    };
    if let Some(renderer) = &mut session.renderer {
        return render(bundle, live, renderer, request).unwrap_or_else(tool_error);
    }
    let mut renderer = match VoxletGpuRenderer::new_headless(1) {
        Ok(mut renderer) => match if session.world.is_some() {
            renderer.try_upload_editable(bundle).map(|_| ())
        } else {
            renderer.try_upload_bundle(bundle)
        } {
            Ok(()) => renderer,
            Err(error) => return tool_error(format!("GPU upload failed: {error}")),
        },
        Err(error) => {
            return tool_error(format!(
                "failed initializing headless GPU renderer: {error}"
            ))
        }
    };
    match render(bundle, live, &mut renderer, request) {
        Ok(response) => {
            session.renderer = Some(renderer);
            response
        }
        Err(error) => tool_error(error),
    }
}

fn render(
    bundle: &mut VoxletWorldBundle,
    live: &VoxletSimulation,
    renderer: &mut VoxletGpuRenderer,
    request: Request,
) -> Result<Value, String> {
    let strip = request.timestamps_ms.is_some();
    let limit = if strip { 512 } else { 4096 };
    let width = request.width.unwrap_or(640).clamp(16, limit);
    let height = request.height.unwrap_or(360).clamp(16, limit);
    let upscale = live
        .pixel_upscale_override
        .unwrap_or_else(|| request.upscale.unwrap_or(2).clamp(1, 8));
    let night = request.night_blend.unwrap_or(live.night_blend);
    let mut samples = Vec::new();
    let mut metadata = json!({
        "source": if request.replaying() { "bundle_replay" } else { "live" },
        "session_time_ms": live.time_ms, "diag_views":request.diag_views,
        "overlay_grid":request.diag_views || request.overlay_grid,
        "night_blend":night, "upscale":upscale
    });
    if request.replaying() {
        metadata["replay_scope"] = json!("Loaded world from time zero with selected clips and current camera settings. Live placement overrides, parameter changes, transitions and GPU particles are excluded.");
    }
    let mut panel = |time| {
        with_sample(live, time, |source, base| {
            // A replay strip can put the same actor in a different place in
            // every panel. Frame and annotate the sampled scene each time.
            let framing;
            let bundle = if request.overlay_grid || request.diag_views {
                framing = Framing::sample(bundle, source);
                framing.scene()
            } else {
                &*bundle
            };
            let mut draw = |camera: CameraState, size| {
                let mut view = source.evaluate_view(
                    base,
                    &ViewSpec {
                        view_id: String::new(),
                        camera,
                        camera_version: base.frame.camera_version,
                        parallax_strength: live.parallax_strength,
                        lod_bias: live.surfel_lod_bias,
                    },
                );
                view.frame.night_blend = night;
                let (rgba, stats) = renderer
                    .render_observation(bundle, &view.frame, size, upscale, time.is_none())
                    .map_err(|e| format!("GPU render failed at {} ms: {e}", view.frame.time_ms))?;
                // Avoid expanding an entire crowd for every tile of a contact sheet.
                let actions: Vec<_> = view
                    .actors
                    .iter()
                    .take(8)
                    .map(|pose| {
                        json!({
                            "actor": pose.actor_id, "requested_clip":pose.requested,
                            "actual_clip":pose.resolved, "transitioning":pose.transitioning,
                        })
                    })
                    .collect();
                samples.push(json!({
                    "time_ms": view.frame.time_ms, "camera": ReplayCamera::from(camera),
                    "actions":actions, "actor_count":view.actors.len(),
                    "actions_truncated":view.actors.len() > actions.len(),
                    "rgba_id":format!("{:016x}", voxlet_format::fnv1a_64(&rgba))
                }));
                if !strip && !request.diag_views {
                    metadata["virtual_width"] = json!(stats.virtual_width);
                    metadata["virtual_height"] = json!(stats.virtual_height);
                    metadata["visible_chunks"] = json!(stats.visible_chunks);
                    metadata["total_chunks"] = json!(stats.total_chunks);
                    metadata["brick_instances"] = json!(stats.brick_instances);
                    metadata["card_instances"] = json!(stats.card_instances);
                    metadata["surfel_instances"] = json!(stats.surfel_instances);
                    metadata["active_surfels"] = json!(stats.active_surfels);
                }
                Ok(rgba)
            };
            if request.diag_views {
                return diagnostic_sheet(bundle, draw);
            }
            let rgba = draw(live.camera, [width, height])?;
            let mut image =
                RgbaImage::from_raw(width, height, rgba).ok_or("invalid rendered RGBA buffer")?;
            if request.overlay_grid {
                draw_world_overlay_on_view(
                    &mut image,
                    0,
                    0,
                    width,
                    height,
                    bundle,
                    &live.camera,
                    &inspect_world_bundle(bundle),
                );
            }
            Ok(image)
        })
    };

    let image = if let Some(times) = &request.timestamps_ms {
        let mut image = RgbaImage::new(width * times.len() as u32, height);
        for (index, &time) in times.iter().enumerate() {
            let mut tile = panel(Some(time))?;
            draw_badge_label(&mut tile, 6, 6, &format!("{time}MS"));
            let x = index as u32 * width;
            image::imageops::replace(&mut image, &tile, i64::from(x), 0);
            if index > 0 {
                for y in 0..height {
                    image.put_pixel(x, y, image::Rgba([42, 48, 62, 255]));
                    image.put_pixel(x - 1, y, image::Rgba([22, 26, 36, 255]));
                }
            }
        }
        metadata["contact_strip"] = json!(true);
        metadata["timestamps_ms"] = json!(times);
        metadata["tile_width"] = json!(width);
        metadata["tile_height"] = json!(height);
        image
    } else {
        let image = panel(request.time_ms)?;
        metadata["time_ms"] = json!(request.time_ms.map(u64::from).unwrap_or(live.time_ms));
        image
    };
    let mut png = Vec::new();
    PngEncoder::new(&mut png)
        .write_image(
            image.as_raw(),
            image.width(),
            image.height(),
            ExtendedColorType::Rgba8,
        )
        .map_err(|e| format!("PNG encode failed: {e}"))?;
    metadata["width"] = json!(image.width());
    metadata["height"] = json!(image.height());
    drop(image);
    metadata["samples"] = json!(samples);
    metadata["png_bytes"] = json!(png.len());
    metadata["image_id"] = json!(format!("{:016x}", voxlet_format::fnv1a_64(&png)));
    Ok(tool_png_ok(metadata, &png))
}

#[cfg(test)]
mod tests;
