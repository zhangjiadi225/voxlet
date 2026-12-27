//! Keep the previous export intact if rendering or encoding fails mid-stream.
use super::OutputFormat;
use std::path::{Path, PathBuf};
use std::{fs, io};
use voxlet_compiler::media::storage::ScratchDir;

pub(super) struct StagedOutput<'a> {
    dir: ScratchDir,
    destination: &'a Path,
    pub path: PathBuf,
}

impl<'a> StagedOutput<'a> {
    pub fn new(destination: &'a Path, format: OutputFormat) -> io::Result<Self> {
        let sequence = format == OutputFormat::PngSeq;
        let parent = if sequence && destination.is_dir() {
            destination
        } else {
            destination.parent().unwrap_or(Path::new("."))
        };
        let dir = ScratchDir::new(parent)?;
        let path = if sequence {
            dir.path().to_owned()
        } else {
            // Preserve the file extension used by FFmpeg to select its muxer.
            dir.path()
                .join(destination.file_name().ok_or(io::ErrorKind::InvalidInput)?)
        };
        Ok(Self {
            dir,
            destination,
            path,
        })
    }

    pub fn publish(self) -> io::Result<()> {
        if self.path != self.dir.path() {
            return fs::rename(self.path, self.destination);
        }
        if !self.destination.exists() {
            return self.dir.publish(self.destination);
        }
        // The caller may render into a directory with unrelated files.
        for entry in fs::read_dir(self.path)? {
            let entry = entry?;
            fs::rename(entry.path(), self.destination.join(entry.file_name()))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_streams_leave_existing_exports_untouched() {
        let root = ScratchDir::new(&std::env::temp_dir()).unwrap();
        for (format, destination) in [
            (OutputFormat::Gif, root.path().join("video.gif")),
            (OutputFormat::PngSeq, root.path().join("frames")),
        ] {
            let file = |path: &Path| {
                if format == OutputFormat::Gif {
                    path.to_owned()
                } else {
                    path.join("frame_00000.png")
                }
            };
            for (payload, publish) in [("original", true), ("partial", false), ("complete", true)] {
                let stage = StagedOutput::new(&destination, format).unwrap();
                fs::write(file(&stage.path), payload).unwrap();
                if publish {
                    stage.publish().unwrap();
                } else {
                    drop(stage);
                    assert_eq!(fs::read_to_string(file(&destination)).unwrap(), "original");
                }
            }
            assert_eq!(fs::read_to_string(file(&destination)).unwrap(), "complete");
        }
    }
}
