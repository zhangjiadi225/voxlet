// Inverse rasterization of fixed particles. The pose and sampling footprint
// select a source ID before any address translation, including mask taps,
// gradient neighbours and the two drawings of a crossfade.
fn grid_slot(table: u32, id: u32) -> u32 {
    return s_voxel_pool[table + (id >> 5u)] + (id & 31u);
}

fn grid_rgba(base: u32, id: u32) -> vec4f {
    var slot = base + id;
    if ((base & 0x80000000u) != 0u) {
        slot = grid_slot(base & 0x7fffffffu, id);
    }
    return unpack4x8unorm(s_voxel_pool[slot]);
}
