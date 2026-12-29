//! 256-byte row-aligned headless GPU texture-to-RGBA8 readback for visual QA & video export.

use crate::types::GpuError;
use std::sync::mpsc;

// A blocking read must have a waitable copy. Browser WebGPU never supplies
// a submission index, and a failed native submission can omit it too.
fn submit_copy(
    queue: &wgpu::Queue,
    encoder: wgpu::CommandEncoder,
) -> Result<wgpu::SubmissionIndex, GpuError> {
    queue
        .submit([encoder.finish()])
        .ok_or_else(|| GpuError::BufferMap("GPU copy did not return a waitable submission".into()))
}

fn wait_for_map(
    device: &wgpu::Device,
    submission: wgpu::SubmissionIndex,
    ready: mpsc::Receiver<Result<(), wgpu::BufferAsyncError>>,
) -> Result<(), GpuError> {
    // Later frames in the export queue can remain in flight.
    device
        .poll(wgpu::PollType::Wait {
            submission_index: Some(submission),
            timeout: None,
        })
        .map_err(|e| GpuError::BufferMap(e.to_string()))?;
    ready
        .recv()
        .map_err(|e| GpuError::BufferMap(e.to_string()))?
        .map_err(|e| GpuError::BufferMap(e.to_string()))
}

pub(crate) fn readback_texture_rgba8(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    tex: &wgpu::Texture,
    width: u32,
    height: u32,
) -> Result<Vec<u8>, GpuError> {
    let unpadded_bytes_per_row = width * 4;
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let padded_bytes_per_row = unpadded_bytes_per_row.div_ceil(align) * align;

    let readback_buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("voxlet-headless-readback"),
        size: (padded_bytes_per_row * height) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });

    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("voxlet-readback-encoder"),
    });
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &readback_buf,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded_bytes_per_row),
                rows_per_image: Some(height),
            },
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    let submission = submit_copy(queue, encoder)?;

    let slice = readback_buf.slice(..);
    let (tx, ready) = mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |res| {
        let _ = tx.send(res);
    });
    wait_for_map(device, submission, ready)?;

    let mapped = slice
        .get_mapped_range()
        .map_err(|e| GpuError::BufferMap(e.to_string()))?;
    let mut rgba = Vec::with_capacity((unpadded_bytes_per_row * height) as usize);
    for row in 0..height {
        let start = (row * padded_bytes_per_row) as usize;
        let end = start + (unpadded_bytes_per_row as usize);
        rgba.extend_from_slice(&mapped[start..end]);
    }
    drop(mapped);
    readback_buf.unmap();
    Ok(rgba)
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) use ring::AsyncReadbackRing;
#[cfg(not(target_arch = "wasm32"))]
pub use ring::MAX_FRAMES_IN_FLIGHT;

#[cfg(not(target_arch = "wasm32"))]
mod ring {
    use super::{mpsc, submit_copy, wait_for_map, GpuError};
    use std::collections::VecDeque;

    pub const MAX_FRAMES_IN_FLIGHT: usize = 3;

    struct Slot {
        buffer: wgpu::Buffer,
        size: [u32; 2],
        pitch: u32,
    }

    struct Pending<T> {
        slot: Slot,
        submission: wgpu::SubmissionIndex,
        ready: mpsc::Receiver<Result<(), wgpu::BufferAsyncError>>,
        metadata: T,
    }

    /// Metadata travels with the mapping, even when callbacks arrive out of order.
    /// Only successfully unmapped slots are recycled. On cancellation or failure
    /// dropping the owned wgpu buffer releases its mapping, including pending maps.
    pub(crate) struct AsyncReadbackRing<T> {
        capacity: usize,
        free: Vec<Slot>,
        pending: VecDeque<Pending<T>>,
    }

    impl<T> Default for AsyncReadbackRing<T> {
        fn default() -> Self {
            Self::new(MAX_FRAMES_IN_FLIGHT)
        }
    }

    impl<T> AsyncReadbackRing<T> {
        pub fn new(slot_count: usize) -> Self {
            Self {
                capacity: slot_count.clamp(1, MAX_FRAMES_IN_FLIGHT),
                free: Vec::new(),
                pending: VecDeque::new(),
            }
        }

        pub fn in_flight(&self) -> usize {
            self.pending.len()
        }

        pub fn is_full(&self) -> bool {
            self.in_flight() == self.capacity
        }

        #[cfg(test)]
        pub fn buffers(&self) -> Vec<wgpu::Buffer> {
            self.free
                .iter()
                .chain(self.pending.iter().map(|p| &p.slot))
                .map(|s| s.buffer.clone())
                .collect()
        }

        pub fn submit(
            &mut self,
            device: &wgpu::Device,
            queue: &wgpu::Queue,
            mut encoder: wgpu::CommandEncoder,
            texture: &wgpu::Texture,
            metadata: T,
        ) -> Result<&mut T, GpuError> {
            if self.is_full() {
                return Err(GpuError::BufferMap("readback ring full".into()));
            }
            let size = [texture.width(), texture.height()];
            let slot = if let Some(i) = self.free.iter().position(|s| s.size == size) {
                self.free.swap_remove(i)
            } else {
                self.free.pop();
                let pitch = (size[0] * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
                let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("media-readback"),
                    size: u64::from(pitch) * u64::from(size[1]),
                    usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                    mapped_at_creation: false,
                });
                Slot {
                    buffer,
                    size,
                    pitch,
                }
            };
            encoder.copy_texture_to_buffer(
                texture.as_image_copy(),
                wgpu::TexelCopyBufferInfo {
                    buffer: &slot.buffer,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(slot.pitch),
                        rows_per_image: Some(size[1]),
                    },
                },
                texture.size(),
            );
            let (tx, ready) = mpsc::channel();
            let submission = submit_copy(queue, encoder)?;
            slot.buffer
                .slice(..)
                .map_async(wgpu::MapMode::Read, move |result| {
                    let _ = tx.send(result);
                });
            self.pending.push_back(Pending {
                slot,
                submission,
                ready,
                metadata,
            });
            Ok(&mut self.pending.back_mut().unwrap().metadata)
        }

        pub fn recv_oldest(&mut self, device: &wgpu::Device) -> Result<(Vec<u8>, T), GpuError> {
            let Pending {
                slot,
                submission,
                ready,
                metadata,
            } = self
                .pending
                .pop_front()
                .ok_or_else(|| GpuError::BufferMap("no pending frame".into()))?;
            wait_for_map(device, submission, ready)?;
            let rgba = unpack_rows(
                &slot
                    .buffer
                    .slice(..)
                    .get_mapped_range()
                    .map_err(|e| GpuError::BufferMap(e.to_string()))?,
                slot.size[0],
                slot.pitch,
            );
            slot.buffer.unmap();
            self.free.push(slot);
            Ok((rgba, metadata))
        }
    }

    fn unpack_rows(mapped: &[u8], width: u32, pitch: u32) -> Vec<u8> {
        let row_bytes = width as usize * 4;
        if row_bytes == pitch as usize {
            // Includes 1920-wide video. Copy the entire mapped frame in one go.
            return mapped.to_vec();
        }
        let rows = mapped.chunks_exact(pitch as usize);
        let mut rgba = Vec::with_capacity(row_bytes * rows.len());
        for row in rows {
            rgba.extend_from_slice(&row[..row_bytes]);
        }
        rgba
    }

    #[test]
    fn unpack_only_removes_row_padding() {
        let packed = vec![123; 1920 * 4 * 2];
        assert_eq!(unpack_rows(&packed, 1920, 1920 * 4), packed);
        let mut padded = [255; 512];
        padded[..4].copy_from_slice(&[1, 2, 3, 4]);
        padded[256..260].copy_from_slice(&[5, 6, 7, 8]);
        assert_eq!(unpack_rows(&padded, 1, 256), [1, 2, 3, 4, 5, 6, 7, 8]);
    }

    #[test]
    fn slot_count_is_bounded_and_allocation_is_lazy() {
        for (requested, expected) in [(0, 1), (1, 1), (2, 2), (3, 3), (4, 3)] {
            let ring = AsyncReadbackRing::<()>::new(requested);
            assert_eq!(ring.capacity, expected);
            assert!(ring.buffers().is_empty());
        }
        assert_eq!(AsyncReadbackRing::<()>::default().capacity, 3);
    }
}
