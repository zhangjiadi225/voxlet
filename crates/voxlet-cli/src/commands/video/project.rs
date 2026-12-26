use super::MediaResult;
use std::fs::{self, File};
use std::ops::Range;
use std::path::Path;
use voxlet_compiler::media::{
    storage::{local_path, read_json, write_json},
    validate::check_project,
    AnchorMode,
};
use voxlet_compiler::pipelines::video::*;
use voxlet_format::media::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Manifest {
    Video,
    Asset,
    Library,
}

pub fn manifest(path: &Path) -> Option<(Manifest, &Path)> {
    let directory = path.is_dir();
    let root = if directory { path } else { path.parent()? };
    for (name, kind, extension) in [
        ("project.json", Manifest::Video, "vxvideo"),
        ("asset.json", Manifest::Asset, "vxasset"),
        ("catalog.json", Manifest::Library, "vxlib"),
    ] {
        if (directory
            && (root.extension().is_some_and(|ext| ext == extension) || root.join(name).is_file()))
            || (!directory && path.file_name().is_some_and(|file| file == name))
        {
            return Some((kind, root));
        }
    }
    None
}

impl Manifest {
    pub fn validate(self, root: &Path) -> Result<(), String> {
        use voxlet_compiler::media::*;
        let report = match self {
            Self::Video => validate_video_project(root),
            Self::Asset => validate_media_asset(root),
            Self::Library => validate_asset_library(root),
        };
        if report.is_valid() {
            Ok(())
        } else {
            Err(report.errors.join("\n"))
        }
    }
}

pub fn project(root: &Path) -> MediaResult<VideoProject> {
    let p = read_json(&local_path(root, "project.json")?)?;
    check_project(&p)?;
    Ok(p)
}

pub struct ProjectLock(File);

impl Drop for ProjectLock {
    fn drop(&mut self) {
        // A concurrent process spawn may briefly duplicate this handle. On
        // Unix closing our copy alone leaves the lock held until the last copy
        // closes, making the next command spuriously report a busy project.
        let _ = self.0.unlock();
    }
}

/// The manifest itself is atomically replaced. Lock a stable sibling across
/// revision checks and writes, including while a background extraction runs.
pub fn project_lock(root: &Path) -> MediaResult<ProjectLock> {
    File::open(local_path(root, "project.json")?)?;
    fs::create_dir_all(local_path(root, "work")?)?;
    let lock = File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(local_path(root, "work/project.lock")?)?;
    match lock.try_lock() {
        Ok(()) => Ok(ProjectLock(lock)),
        Err(fs::TryLockError::WouldBlock) => Err("project has an active writer".into()),
        Err(e) => Err(e.into()),
    }
}

pub fn annotate(
    root: &Path,
    targets: Vec<AnnotationTarget>,
    base_revision: Option<u32>,
) -> MediaResult<u32> {
    let _lock = project_lock(root)?;
    let mut p = project(root)?;
    if base_revision.is_some_and(|rev| rev != p.revision) {
        return Err(format!("base_revision conflict: current revision is {}", p.revision).into());
    }
    p.annotations = targets;
    p.revision = p.revision.checked_add(1).ok_or("revision overflow")?;
    check_project(&p)?;
    write_json(&local_path(root, "project.json")?, &p)?;
    Ok(p.revision)
}

pub fn review(
    root: &Path,
    out: &Path,
    shot: Option<&str>,
    range: Option<Range<u32>>,
) -> MediaResult<ReviewSheet> {
    let selection = match (shot, range) {
        (Some(_), Some(_)) => return Err("choose shot or range".into()),
        (Some(id), None) => ShotOrRange::Shot(id),
        (None, Some(r)) => ShotOrRange::Range(r),
        (None, None) => ShotOrRange::Range(0..project(root)?.source.frame_count),
    };
    if !out
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("png"))
    {
        return Err("review output must be a PNG".into());
    }
    let sidecar = out.with_extension("json");
    if sidecar.exists() && sidecar.canonicalize()? == root.join("project.json").canonicalize()? {
        return Err("review cell map would overwrite the project manifest".into());
    }
    Ok(render_review_contact_sheet(root, selection, out)?)
}

pub fn anchor(value: Option<&str>) -> MediaResult<AnchorMode> {
    Ok(match value.unwrap_or("centroid") {
        "centroid" => AnchorMode::Centroid,
        "bottom-center" | "bottom_center" => AnchorMode::BottomCenter,
        "top-left" | "top_left" => AnchorMode::TopLeft,
        other => return Err(format!("unknown anchor {other}").into()),
    })
}

/// Only these built-ins and host-configured programs are visible to MCP callers.
/// VOXLET_VIDEO_ADAPTERS_JSON is a map from id to {"program": "...", "args": [...]}.
pub fn registered_adapter(id: &str) -> MediaResult<Box<dyn VideoAdapter + Send>> {
    match id {
        "builtin-luma" | "builtin_luma" => Ok(Box::new(BuiltinLumaMatteAdapter)),
        "builtin-box" | "builtin_box" => Ok(Box::new(BuiltinBoxGrabAdapter)),
        _ => {
            let config: serde_json::Value = serde_json::from_str(
                &std::env::var("VOXLET_VIDEO_ADAPTERS_JSON").unwrap_or_else(|_| "{}".into()),
            )?;
            let entry = config
                .get(id)
                .or_else(|| config.as_array()?.iter().find(|item| item["id"] == id))
                .ok_or_else(|| format!("unregistered video adapter {id}"))?;
            let program = entry["program"].as_str().ok_or("invalid adapter program")?;
            let args = entry
                .get("args")
                .cloned()
                .map(serde_json::from_value)
                .transpose()?
                .unwrap_or_default();
            Ok(Box::new(VideoAdapterSpec {
                id: id.into(),
                program: program.into(),
                args,
            }))
        }
    }
}

pub fn all_tracks(root: &Path) -> MediaResult<PromoteOptions> {
    let p = project(root)?;
    let mut slices = Vec::new();
    for track in &p.layers {
        for shot in &p.shots {
            let first = track
                .samples
                .partition_point(|s| s.frame_id < shot.start_frame);
            let last = track
                .samples
                .partition_point(|s| s.frame_id < shot.end_frame);
            if track.samples[first..last]
                .iter()
                .any(|s| s.visibility != Visibility::Occluded)
            {
                slices.push(ReviewedSlice {
                    asset_id: format!("{}-{}", track.id, shot.id),
                    track_id: track.id.clone(),
                    shot_id: shot.id.clone(),
                    ..Default::default()
                });
            }
        }
    }
    Ok(PromoteOptions { slices })
}

#[cfg(test)]
mod tests {
    use super::*;
    use voxlet_compiler::media::storage::ScratchDir;

    #[test]
    fn a_duplicated_handle_cannot_extend_a_completed_project_write() {
        let project = ScratchDir::new(&std::env::temp_dir()).unwrap();
        let root = project.path();
        fs::write(root.join("project.json"), b"{}").unwrap();
        let writer = project_lock(root).unwrap();
        // Model another thread spawning a child while the lock is held.
        let inherited = writer.0.try_clone().unwrap();
        let assert_busy = || {
            assert!(matches!(
                project_lock(root),
                Err(e) if e.to_string() == "project has an active writer"
            ));
        };
        assert_busy();
        drop(writer);
        let next = project_lock(root).unwrap();
        drop(inherited);
        assert_busy();
        drop(next);
        project_lock(root).unwrap();
    }
}
