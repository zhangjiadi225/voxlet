//! Track the last words written to one buffer slot, independent of frame order.
//! A view change, a seek or a hidden part reappearing may all reuse that slot.
use std::ops::Range;

#[derive(Default)]
pub(crate) struct PoseUpload {
    words: Vec<u32>,
}

impl PoseUpload {
    pub fn write(
        &mut self,
        queue: &wgpu::Queue,
        buffer: &wgpu::Buffer,
        offset: usize,
        next: &[u32],
    ) -> bool {
        if let Some(range) = self.update(next) {
            queue.write_buffer(
                buffer,
                ((offset + range.start) * 4) as u64,
                bytemuck::cast_slice(&next[range]),
            );
            return true;
        }
        false
    }

    // Compare float bits exactly. Keep scattered edits in one write instead
    // of allocating a staging buffer for every moving joint.
    fn update(&mut self, next: &[u32]) -> Option<Range<usize>> {
        if self.words.len() != next.len() {
            self.words.clear();
            self.words.extend_from_slice(next);
            return (!next.is_empty()).then_some(0..next.len());
        }
        if self.words == next {
            return None;
        }
        let mut changes = self
            .words
            .iter()
            .zip(next)
            .enumerate()
            .filter_map(|(i, (a, b))| (a != b).then_some(i));
        let start = changes.next()?;
        let end = changes.next_back().unwrap_or(start) + 1;
        self.words[start..end].copy_from_slice(&next[start..end]);
        Some(start..end)
    }
}

#[test]
fn pose_ranges_follow_the_destination_even_after_a_seek_or_resize() {
    let mut slot = PoseUpload::default();
    let rest = [0; 8];
    let mut pose = rest;
    pose[3] = (-0.0_f32).to_bits();
    assert_eq!(slot.update(&rest), Some(0..8));
    assert_eq!(slot.update(&rest), None);
    assert_eq!(slot.update(&pose), Some(3..4));
    pose[1] = 3;
    pose[7] = 1;
    assert_eq!(slot.update(&pose), Some(1..8));
    assert_eq!(slot.update(&rest), Some(1..8));
    assert_eq!(slot.update(&rest), None);
    assert_eq!(slot.update(&[]), None);
    assert_eq!(slot.update(&pose[..2]), Some(0..2));
    assert_eq!(slot.update(&pose), Some(0..8));
}
