use super::{bad, charge, deserialize, serialize, Result};
use crate::{SparseSurfaceVolume, VoxelBrickFrame, SUBBLOCK_VOXELS, SURFACE_BLOCK_WORDS};

const MASK_WORDS: usize = SUBBLOCK_VOXELS / 32;
type Surface = ([u16; 3], Vec<u32>, Vec<[u32; MASK_WORDS]>, Vec<[u32; 2]>);

pub fn encode(frame: &VoxelBrickFrame) -> Result<Vec<u8>> {
    let surface = if let Some(s) = &frame.sparse_surface {
        let mut masks = Vec::with_capacity(s.blocks.len());
        let mut values = Vec::new();
        for block in &s.blocks {
            if block.len() != SURFACE_BLOCK_WORDS {
                return Err(bad("invalid sparse block length"));
            }
            let mut mask = [0u32; MASK_WORDS];
            for (i, &pair) in block.as_chunks::<2>().0.iter().enumerate() {
                // Even a transparent voxel can carry nonzero data that must survive a round trip.
                if pair != [0, 0] {
                    mask[i / 32] |= 1 << (i % 32);
                    values.push(pair);
                }
            }
            masks.push(mask);
        }
        Some((s.grid_dims, &s.macro_cells, masks, values))
    } else {
        None
    };
    serialize(&(&frame.name, &frame.voxels, surface))
}

pub fn decode(data: &[u8], budget: &mut usize) -> Result<VoxelBrickFrame> {
    let (name, voxels, surface): (String, Vec<u8>, Option<Surface>) = deserialize(data)?;
    charge(budget, voxels.len(), 1)?;
    let sparse_surface = if let Some((grid_dims, macro_cells, masks, values)) = surface {
        charge(budget, masks.len(), SURFACE_BLOCK_WORDS * 4)?;
        let mut values = values.into_iter();
        let mut blocks = Vec::with_capacity(masks.len());
        for mask in masks {
            let mut block = vec![0; SURFACE_BLOCK_WORDS];
            for (word, mut bits) in mask.into_iter().enumerate() {
                while bits != 0 {
                    let i = 2 * (32 * word + bits.trailing_zeros() as usize);
                    block[i..i + 2].copy_from_slice(
                        &values.next().ok_or_else(|| bad("missing sparse voxel"))?,
                    );
                    bits &= bits - 1;
                }
            }
            blocks.push(block);
        }
        if values.len() != 0 {
            return Err(bad("extra sparse voxels"));
        }
        Some(SparseSurfaceVolume {
            grid_dims,
            macro_cells,
            blocks,
        })
    } else {
        None
    };
    Ok(VoxelBrickFrame {
        name,
        voxels,
        sparse_surface,
    })
}
