use serde::{Deserialize, Serialize};

/// Seconds per timestamp tick. A frame may span any number of ticks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MediaTimeBase {
    pub num: u32,
    pub den: u32,
}

impl MediaTimeBase {
    pub fn validate(self) -> Result<(), &'static str> {
        if self.num == 0 || self.den == 0 {
            return Err("media time base must be positive");
        }
        Ok(())
    }

    /// Convert ticks to the nearest output tick, including negative stream offsets.
    pub fn rescale(self, pts: i64, output: Self) -> Result<i64, &'static str> {
        self.validate()?;
        output.validate()?;
        let num = i128::from(pts) * i128::from(self.num) * i128::from(output.den);
        let den = i128::from(self.den) * i128::from(output.num);
        i64::try_from((num + num.signum() * (den / 2)) / den).map_err(|_| "timestamp out of range")
    }

    pub fn frame_time_us(self, pts: i64) -> Result<i64, &'static str> {
        self.sample_at(pts, 1_000_000)
    }

    /// Audio sample index at a given PTS, relative to the same origin.
    pub fn sample_at(self, pts: i64, sample_rate: u32) -> Result<i64, &'static str> {
        self.rescale(
            pts,
            Self {
                num: 1,
                den: sample_rate,
            },
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrameStamp {
    pub frame_id: u32,
    pub pts: i64,
    pub duration: i64,
}

/// Dense frame IDs allow direct seeking. Never infer VFR timing from a frame index.
pub fn validate_frames(frames: &[FrameStamp]) -> Result<(), &'static str> {
    if frames.is_empty() {
        return Err("empty timeline");
    }
    for (i, frame) in frames.iter().enumerate() {
        if frame.frame_id as usize != i
            || frame.duration <= 0
            || frame.pts.checked_add(frame.duration).is_none()
            || (i > 0 && frames[i - 1].pts >= frame.pts)
        {
            return Err("invalid frame id, duration or non-monotonic PTS");
        }
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PixelRect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

impl PixelRect {
    pub fn within(self, [width, height]: [u32; 2]) -> bool {
        self.x >= 0
            && self.y >= 0
            && self.width > 0
            && self.height > 0
            && i64::from(self.x) + i64::from(self.width) <= i64::from(width)
            && i64::from(self.y) + i64::from(self.height) <= i64::from(height)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ColorSpaceTag {
    Srgb,
    Bt709,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlobRef {
    pub rel_path: String,
    pub sha256: Option<String>,
    pub width: u32,
    pub height: u32,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_rational_clock_and_signed_offsets() {
        let t = MediaTimeBase {
            num: 1001,
            den: 30000,
        };
        assert_eq!(t.frame_time_us(30).unwrap(), 1_001_000);
        assert_eq!(t.sample_at(-30, 48000).unwrap(), -48048);
        assert!(t.sample_at(3, 0).is_err());
        assert!(t.frame_time_us(i64::MAX).is_err());
        assert!(MediaTimeBase { num: 0, den: 1 }.validate().is_err());
    }
}
