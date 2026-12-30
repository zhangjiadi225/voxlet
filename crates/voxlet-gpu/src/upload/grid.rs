//! A grid's source ID is independent of the slot storing its color. A table
//! points each run of 32 IDs to a resident page. Empty runs share one zero
//! page, unchanged runs share their prior payload across drawings. Direct
//! seeks and both endpoints of a blend take one lookup. Dense data keeps
//! its direct layout if cheaper, indexed animations keep their paged LRU.
use voxlet_format::PixelCardAsset;

const PAGE: usize = 32;
pub(crate) const SPARSE: u32 = 1 << 31;

pub(super) struct SparseGrid<'a> {
    /// Absolute pool offsets, in words for RGBA or bytes for materials.
    pages: Vec<u32>,
    runs: Vec<&'a [u8]>,
    bytes: usize,
}

impl<'a> SparseGrid<'a> {
    pub(super) fn plan(card: &'a PixelCardAsset, base: u64, limit: u64) -> Option<Self> {
        if card.is_indexed_palette() {
            return None;
        }
        let (frames, unit) = if card.rgba_frames.is_empty() {
            (&card.frames, 1)
        } else {
            (&card.rgba_frames, 4)
        };
        let cells = usize::from(card.width) * usize::from(card.height);
        let stride = cells.checked_mul(unit)?;
        let per_frame = cells.div_ceil(PAGE);
        let page_count = per_frame.checked_mul(frames.len())?;
        let dense = stride.checked_mul(frames.len())?;
        let step = PAGE * unit;
        let mut bytes = page_count.checked_mul(4)?.checked_add(step)?;
        let available = usize::try_from(limit.saturating_sub(base)).unwrap_or(usize::MAX);
        let budget = dense.min(available.saturating_add(1));
        if bytes >= budget || frames.iter().any(|f| f.len() != stride) {
            return None;
        }
        let zero = &[0; PAGE * 4][..step];
        let empty = u32::try_from((base + (bytes - step) as u64) / unit as u64).ok()?;
        let mut pages = Vec::with_capacity(page_count);
        let mut runs = vec![zero];
        let mut prev: &[u8] = &[];
        for frame in frames {
            // Keep long contiguous copies as one slice. A transparent pixel
            // with hidden RGB still stores all its bits for the bevel pass.
            let mut run = None;
            for (page, chunk) in frame.chunks(step).enumerate() {
                let start = page * step;
                let shared = if chunk == &zero[..chunk.len()] {
                    Some(empty.to_le())
                } else if !prev.is_empty() && prev[start..start + chunk.len()] == *chunk {
                    Some(pages[pages.len() - per_frame])
                } else {
                    None
                };
                if let Some(slot) = shared {
                    if let Some(begin) = run.take() {
                        runs.push(&frame[begin..start]);
                    }
                    pages.push(slot);
                } else {
                    run.get_or_insert(start);
                    let slot = (base + bytes as u64) / unit as u64;
                    bytes = bytes.checked_add(chunk.len())?;
                    if bytes >= budget {
                        return None;
                    }
                    pages.push(u32::try_from(slot).ok()?.to_le());
                }
            }
            if let Some(begin) = run {
                runs.push(&frame[begin..]);
            }
            prev = frame;
        }
        Some(Self { pages, runs, bytes })
    }

    pub(super) fn bytes(&self) -> u64 {
        self.bytes as u64
    }

    pub(super) fn append(self, card: &PixelCardAsset, pool: &mut Vec<u8>) -> Vec<u32> {
        let stride = self.pages.len() / card.frame_count();
        let base = pool.len() / 4;
        pool.extend_from_slice(bytemuck::cast_slice(&self.pages));
        for run in self.runs {
            pool.extend_from_slice(run);
        }
        (0..card.frame_count())
            .map(|i| (base + i * stride) as u32)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{tests::make_card_test_bundle, VoxletGpuRenderer};

    #[test]
    fn sparse_tables_preserve_hidden_rgb_partial_pages_and_previous_drawings() {
        let mut bundle = make_card_test_bundle();
        let card = &mut bundle.cards[0];
        card.width = (PAGE * 3 + 1) as u16;
        card.height = 1;
        let mut plane = vec![0u8; usize::from(card.width) * 4];
        plane[0..4].copy_from_slice(&[4, 3, 2, 0]);
        plane[PAGE * 12 + 3] = 1;
        card.rgba_frames = vec![plane.clone(), plane.clone(), plane];
        card.rgba_frames[1][PAGE * 4 + 3] = 127;
        let upload =
            VoxletGpuRenderer::prepare_voxel_pool(&bundle, &wgpu::Limits::default(), 0).unwrap();
        assert_eq!(upload.card_frame_offsets[0].palette_word_offset, SPARSE);
        let words = upload.pool_bytes.as_chunks::<4>().0;
        assert_eq!(words.len(), 12 + PAGE * 3 + 1);
        let table = |i: usize| u32::from_le_bytes(words[i]);
        assert_eq!(table(0), table(4));
        assert_eq!(table(0), table(8));
        assert_eq!(words[table(1) as usize], [0; 4]);
        assert_eq!(table(1), table(9));
        assert_eq!(words[table(0) as usize], [4, 3, 2, 0]);
        assert_eq!(words[table(5) as usize][3], 127);
        assert_eq!(words[table(11) as usize][3], 1);
        let small = wgpu::Limits {
            max_buffer_size: upload.pool_bytes.len() as u64 - 1,
            ..Default::default()
        };
        assert!(VoxletGpuRenderer::prepare_voxel_pool(&bundle, &small, 0).is_err());
    }
}
