use super::super::{Analysis, Assignment, Clip, Confirmation, Match, Options};
use super::Track;

pub(super) fn track(scan: &Analysis, [x, y]: [u16; 2]) -> Result<Track, String> {
    let first = scan.frames[0]
        .regions
        .iter()
        .find(|r| {
            r.runs
                .iter()
                .any(|&[row, l, r]| row == y && (l..r).contains(&x))
        })
        .ok_or("seed must select a visible pixel of the first cell")?;
    let mut track = Track {
        points: vec![[x, y]],
        regions: vec![first.id],
        lost_at: None,
    };
    let mut pixel = [x, y];
    let mut previous = first.id;
    for (i, frame) in scan.frames.iter().enumerate().skip(1) {
        let next = frame.regions.iter().find_map(|r| match r.previous {
            Match::UniqueTranslation { region, delta_px } if region == previous => {
                Some((r.id, delta_px))
            }
            _ => None,
        });
        let Some((id, [dx, dy])) = next else {
            track.lost_at = Some(i);
            break;
        };
        // UniqueTranslation compared the full shape and all RGBA values.
        // Every translated member of the old region exists in the new one.
        pixel = [
            (i32::from(pixel[0]) + dx) as u16,
            (i32::from(pixel[1]) + dy) as u16,
        ];
        previous = id;
        track.points.push(pixel);
        track.regions.push(id);
    }
    Ok(track)
}

pub(super) fn draft(
    scan: &Analysis,
    track: Option<&Track>,
    frame_ms: Option<u32>,
) -> Result<Option<Options>, String> {
    let n = scan.frames.len() as u32;
    let clip = match frame_ms {
        Some(ms) => {
            let duration = n.checked_mul(ms).ok_or("animation clock overflow")?;
            if duration < 16 {
                return Err("animation duration must be at least 16 ms".into());
            }
            Some(Clip {
                action: "sequence".into(),
                edges_ms: (0..=n).map(|i| i * ms).collect(),
                looped: false,
            })
        }
        None if n > 1 => return Ok(None),
        None => None,
    };
    if track.is_some_and(|t| t.lost_at.is_some()) {
        return Ok(None);
    }
    // Only separate a single, unambiguously tracked region. Everything else
    // remains a single drawing on the input canvas with no semantic labels.
    let remaining: Vec<Vec<u32>> = scan
        .frames
        .iter()
        .enumerate()
        .map(|(i, frame)| {
            frame
                .regions
                .iter()
                .map(|r| r.id)
                .filter(|&id| track.is_none_or(|t| t.regions[i] != id))
                .collect()
        })
        .collect();
    let mut parts = Vec::new();
    if remaining.iter().any(|v| !v.is_empty()) {
        parts.push(Assignment {
            part: "drawing".into(),
            role: "drawing".into(),
            side: None,
            parent: None,
            regions: remaining,
            pivots: Vec::new(),
        });
    }
    if let Some(track) = track {
        parts.push(Assignment {
            part: "tracked".into(),
            role: "drawing".into(),
            side: None,
            parent: None,
            regions: track.regions.iter().map(|&id| vec![id]).collect(),
            pivots: track.points.clone(),
        });
    }
    if parts.is_empty() {
        return Ok(None);
    }
    Ok(Some(Options {
        grid: scan.grid,
        group: scan.group,
        confirm: Some(Confirmation {
            source_id: scan.source_id.clone(),
            entity_id: "sprite".into(),
            rep: "pixels".into(),
            license: String::new(),
            parts,
            clip,
        }),
    }))
}
