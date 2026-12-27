use super::{super::Frame, Budget};
use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct Silhouette {
    /// Local x, y, width, height. Alpha > 0 counts, including soft edges.
    pub bounds: [u16; 4],
    /// Outer bottom edge between the extreme visible supports. May be in a
    /// gap. This is geometric evidence, never a claim that a foot was found.
    pub bottom: [u16; 2],
    pub bottom_spans: usize,
    pub touches_bottom: bool,
    /// A top-center label anchor on the bounds, independent of anatomy.
    pub top: [u16; 2],
    #[serde(skip_serializing_if = "Option::is_none")]
    pub runs: Option<Vec<[u16; 3]>>,
}

pub(super) fn extract(
    frame: &Frame,
    canvas: [u16; 2],
    include_runs: bool,
    budget: &mut Budget,
) -> Result<Silhouette, String> {
    let mut left = canvas[0];
    let mut top = canvas[1];
    let mut right = 0;
    let mut bottom = 0;
    for part in &frame.regions {
        let [x, y, w, h] = part.bounds;
        left = left.min(x);
        right = right.max(x + w);
        top = top.min(y);
        bottom = bottom.max(y + h);
    }

    // Adjacent regions may differ in color but still form one visible span.
    // With compact output, only the last occupied row needs merging.
    let mut runs = Vec::<[u16; 3]>::new();
    for run in frame.regions.iter().flat_map(|r| &r.runs) {
        if include_runs || run[0] + 1 == bottom {
            budget.charge(128)?;
            runs.push(*run);
        }
    }
    runs.sort_unstable();
    runs.dedup_by(|next, previous| {
        if previous[0] == next[0] && previous[2] == next[1] {
            previous[2] = next[2];
            true
        } else {
            false
        }
    });
    let supports = &runs[runs.partition_point(|r| r[0] + 1 < bottom)..];
    let first = supports[0][1];
    let end = supports[supports.len() - 1][2];
    Ok(Silhouette {
        bounds: [left, top, right - left, bottom - top],
        bottom: [first + (end - first) / 2, bottom],
        bottom_spans: supports.len(),
        touches_bottom: bottom == canvas[1],
        top: [left + (right - left) / 2, top],
        runs: include_runs.then_some(runs),
    })
}
