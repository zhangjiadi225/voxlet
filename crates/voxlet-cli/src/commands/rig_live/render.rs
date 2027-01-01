//! Headless GPU renderer and RGBA8 readback for `voxlet rig-live`.

use std::sync::mpsc;

use voxlet_gpu::particle_rig::RigRenderer;
use voxlet_gpu::VoxletGpuRenderer;
use voxlet_sim::particle_rig::Actor;

/// Headless GPU output target for a single `Actor` instance.
pub(super) struct Output {
    device: wgpu::Device,
    queue: wgpu::Queue,
    rig: RigRenderer,
    staging: wgpu::Buffer,
    size: [u32; 2],
    pitch: u32,
}

impl Output {
    /// Initializes a headless GPU device and rig renderer bound to `actor`.
    pub(super) fn new(actor: &Actor) -> Result<Self, String> {
        // `voxlet_gpu::headless` and `voxlet_gpu::readback` are crate-private, so
        // reuse `VoxletGpuRenderer::new_headless` for device/queue bootstrap.
        let gpu = VoxletGpuRenderer::new_headless(1)
            .map_err(|e| format!("headless GPU init failed: {e}"))?;
        let device = gpu.device.clone();
        let queue = gpu.queue.clone();
        drop(gpu);

        let rig = RigRenderer::new(&device, actor)?;
        let texture = rig.texture();
        let size = [texture.width(), texture.height()];
        let pitch = (size[0] * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let byte_len = u64::from(pitch) * u64::from(size[1]);
        if byte_len > device.limits().max_buffer_size {
            return Err("rig output exceeds device readback buffer limit".into());
        }

        let staging = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("voxlet-rig-live-readback"),
            size: byte_len,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        Ok(Self {
            device,
            queue,
            rig,
            staging,
            size,
            pitch,
        })
    }

    /// Runs `RigRenderer::draw` on the GPU and reads back tightly packed straight RGBA8 pixels.
    pub(super) fn rgba(&mut self, actor: &Actor) -> Result<Vec<u8>, String> {
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("voxlet-rig-live-encoder"),
            });
        self.rig.draw(&self.queue, &mut encoder, actor)?;

        let texture = self.rig.texture();
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &self.staging,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(self.pitch),
                    rows_per_image: Some(self.size[1]),
                },
            },
            texture.size(),
        );

        let submission = self
            .queue
            .submit([encoder.finish()])
            .ok_or_else(|| "GPU readback did not return a waitable submission".to_string())?;

        let slice = self.staging.slice(..);
        let (tx, ready) = mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx.send(res);
        });
        self.device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(submission),
                timeout: None,
            })
            .map_err(|e| format!("GPU readback poll failed: {e}"))?;
        ready
            .recv()
            .map_err(|e| format!("GPU readback channel failed: {e}"))?
            .map_err(|e| format!("GPU readback map failed: {e}"))?;

        let result = slice
            .get_mapped_range()
            .map(|mapped| unpack_rows(&mapped, self.size[0], self.pitch))
            .map_err(|e| format!("GPU readback mapped range failed: {e}"));
        self.staging.unmap();
        result
    }
}

fn unpack_rows(mapped: &[u8], width: u32, pitch: u32) -> Vec<u8> {
    let row_bytes = width as usize * 4;
    if row_bytes == pitch as usize {
        return mapped.to_vec();
    }
    let rows = mapped.chunks_exact(pitch as usize);
    let mut rgba = Vec::with_capacity(row_bytes * rows.len());
    for row in rows {
        rgba.extend_from_slice(&row[..row_bytes]);
    }
    rgba
}

#[cfg(test)]
mod tests {
    use super::unpack_rows;

    #[test]
    fn unpack_rows_strips_alignment_padding() {
        let packed = vec![42u8; 256 * 2];
        assert_eq!(unpack_rows(&packed, 64, 256), packed);

        let mut padded = vec![0u8; 512];
        padded[..8].copy_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8]);
        padded[256..264].copy_from_slice(&[9, 10, 11, 12, 13, 14, 15, 16]);
        assert_eq!(
            unpack_rows(&padded, 2, 256),
            vec![1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16]
        );
    }
}
