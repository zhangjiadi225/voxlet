use super::Group;
use image::RgbaImage;
use serde::Serialize;
use std::collections::BTreeMap;
use voxlet_format::VoxletLimits;

#[derive(Debug, Serialize)]
pub struct Frame {
    pub regions: Vec<Candidate>,
}

#[derive(Debug, Serialize)]
pub struct Candidate {
    pub id: u32,
    /// Origin and size in the current frame.
    pub bounds: [u16; 4],
    pub pixels: u32,
    pub first_rgba: [u8; 4],
    /// [row, inclusive start, exclusive end]. The region number labels each run.
    pub runs: Vec<[u16; 3]>,
    pub previous: Match,
}

#[derive(Debug, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Match {
    Unknown,
    Ambiguous {
        prior_count: usize,
        current_count: usize,
    },
    /// Exact equality of translated visible pixels, with no semantic claim.
    UniqueTranslation {
        region: u32,
        delta_px: [i32; 2],
    },
}

impl Candidate {
    pub(super) fn coords(&self) -> impl Iterator<Item = (u16, u16)> + '_ {
        self.runs
            .iter()
            .flat_map(|&[y, l, r]| (l..r).map(move |x| (x, y)))
    }
}

// Compare the actual relative coordinates and colors. Two identical islands
// stay ambiguous even if one is closer to an earlier bounding box.
type Pattern = Vec<(u16, u16, [u8; 4])>;
type Patterns = BTreeMap<Pattern, Vec<usize>>;

pub(super) fn analyze(images: &[RgbaImage], group: Group) -> Result<Vec<Frame>, String> {
    let mut result = Vec::<Frame>::new();
    let mut prior = Patterns::new();
    // The query is also represented as a JSON tree in both host transports.
    // Charge for the keys, arrays, match and run values, independent of host
    // pointer width. A noisy RGBA frame can have a candidate for every pixel.
    let mut remaining = VoxletLimits::default().max_uncompressed_bytes;
    for image in images {
        let mut frame = components(image, group, &mut remaining)?;
        if images.len() == 1 {
            result.push(frame);
            break;
        }
        let mut current = Patterns::new();
        for (i, c) in frame.regions.iter().enumerate() {
            let [left, top, _, _] = c.bounds;
            let pattern = c
                .coords()
                .map(|(x, y)| (x - left, y - top, image.get_pixel(x.into(), y.into()).0))
                .collect();
            current.entry(pattern).or_default().push(i);
        }
        if let Some(last) = result.last() {
            for (pattern, now) in &current {
                let Some(before) = prior.get(pattern) else {
                    continue;
                };
                for &index in now {
                    let c = &mut frame.regions[index];
                    c.previous = if let ([i], [_]) = (before.as_slice(), now.as_slice()) {
                        let p = &last.regions[*i];
                        Match::UniqueTranslation {
                            region: p.id,
                            delta_px: [
                                i32::from(c.bounds[0]) - i32::from(p.bounds[0]),
                                i32::from(c.bounds[1]) - i32::from(p.bounds[1]),
                            ],
                        }
                    } else {
                        Match::Ambiguous {
                            prior_count: before.len(),
                            current_count: now.len(),
                        }
                    };
                }
            }
        }
        prior = current;
        result.push(frame);
    }
    Ok(result)
}

fn components(image: &RgbaImage, group: Group, remaining: &mut usize) -> Result<Frame, String> {
    let (w, h) = image.dimensions();
    let mut seen = vec![false; (w * h) as usize];
    let mut regions = Vec::new();
    for (x, y, color) in image.enumerate_pixels() {
        let origin = (w * y + x) as usize;
        if color[3] == 0 || seen[origin] {
            continue;
        }
        *remaining = remaining
            .checked_sub(1024)
            .ok_or("too many disconnected regions")?;
        let mut queue = vec![(y, x)];
        seen[origin] = true;
        let mut next = 0;
        let (mut left, mut right, mut bottom) = (x, x, y);
        while next < queue.len() {
            let (v, u) = queue[next];
            next += 1;
            left = left.min(u);
            right = right.max(u);
            bottom = bottom.max(v);
            for (a, b) in [
                (u.wrapping_sub(1), v),
                (u + 1, v),
                (u, v.wrapping_sub(1)),
                (u, v + 1),
            ] {
                if a >= w || b >= h {
                    continue;
                }
                let i = (w * b + a) as usize;
                if seen[i] {
                    continue;
                }
                let other = image.get_pixel(a, b);
                if other[3] == 0 || (matches!(group, Group::Rgba) && other != color) {
                    continue;
                }
                seen[i] = true;
                queue.push((b, a));
            }
        }
        queue.sort_unstable();
        let pixels = queue.len() as u32;
        let mut runs = Vec::<[u16; 3]>::new();
        for (row, col) in queue {
            let (row, col) = (row as u16, col as u16);
            if let Some(run) = runs.last_mut() {
                if run[0] == row && run[2] == col {
                    run[2] += 1;
                    continue;
                }
            }
            *remaining = remaining.checked_sub(128).ok_or("too many region runs")?;
            runs.push([row, col, col + 1]);
        }
        regions.push(Candidate {
            id: regions.len() as u32 + 1,
            pixels,
            bounds: [
                left as u16,
                y as u16,
                (right - left + 1) as u16,
                (bottom - y + 1) as u16,
            ],
            first_rgba: color.0,
            runs,
            previous: Match::Unknown,
        });
    }
    Ok(Frame { regions })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fragmented_sheets_debit_the_shared_result_budget() {
        let tiles = RgbaImage::from_fn(5, 2, |x, _| image::Rgba([x as u8, 0, 0, 255]));
        let mut budget = 2048;
        assert!(components(&tiles, Group::Alpha, &mut budget).is_ok());
        assert!(components(&tiles, Group::Rgba, &mut budget).is_err());
        let mut fresh = 2048;
        assert!(components(&tiles, Group::Rgba, &mut fresh).is_err());
    }
}
