// One ordered stream per actor. Its local source addresses and normalized
// geometry outlive the clock; a seek alone never reruns these kernels.
struct Sample {
    pos_size: vec4f,
    packed: vec4u, // straight RGBA8 and original address
}

struct LocalSample {
    xy: vec2f,
    z: f32,
    size: f32,
    color: u32,
    address: u32,
}

struct Placement {
    world: mat4x4f,
    size_pivot: vec4f,
    target_scale: vec4f,
    origin_size: vec4f,
    pool: vec4u,
    lanes: vec4u,
}

struct Step {
    lanes: vec4u,    // source offset, count, output offset, subdivisions
    controls: vec4u, // glow, cue index, current run length, input key offset
}

struct Bounds {
    low: vec4f,
    high: vec4f,
}

@group(1) @binding(0) var<uniform> job: Step;
@group(1) @binding(1) var<storage, read_write> points: array<Sample>;
@group(1) @binding(2) var<storage, read_write> keys: array<vec2u>;
@group(1) @binding(3) var<storage, read_write> blocks: array<Bounds>;
@group(1) @binding(4) var<storage, read_write> records: array<vec4u>;
@group(1) @binding(5) var<storage, read> source: array<LocalSample>;
@group(1) @binding(6) var<uniform> part: Placement;
@group(1) @binding(7) var<storage, read_write> centers: array<vec4f>;

@compute @workgroup_size(128)
fn rigid(@builtin(global_invocation_id) gid: vec3u) {
    if gid.x >= part.lanes.y { return; }
    let p = source[gid.x];
    var world = (part.world * vec4f(p.xy, p.z, 1.)).xyz;
    if part.pool.x == 1u {
        let uv = p.xy / vec2f(part.lanes.zw);
        let offset = (vec2f(uv.x, 1. - uv.y) - part.size_pivot.zw) * part.size_pivot.xy;
        world = part.world[3].xyz + part.world[0].xyz * offset.x + part.world[1].xyz * offset.y;
    }
    if part.pool.x == 2u {
        let right = u_cam.cam_right.xyz;
        let up = u_cam.cam_up.xyz;
        let d = world - part.target_scale.xyz;
        world = part.origin_size.xyz + (right * dot(d, right) + up * dot(d, up)) * part.target_scale.w;
    }
    var color = p.color;
    if part.pool.y == 1u {
        color = pack4x8unorm(grid_rgba(part.pool.z | part.pool.w, p.color));
    } else if part.pool.y == 2u {
        color = s_voxel_pool[part.pool.w + read_pool_byte(part.pool.z + p.color)];
    } else if part.pool.y == 3u {
        var slot = part.pool.z + p.color;
        if part.pool.w != 0u { slot = grid_slot(part.pool.z, p.color); }
        color = pack4x8unorm(resolve_material_color(read_pool_byte(slot)).day_rgba);
    }
    points[part.lanes.x + gid.x] = Sample(vec4f(world, p.size * part.origin_size.w),
                                          vec4u(color, p.address, 0u, 0u));
}

var<workgroup> nearby: array<vec2u, 128>;
var<workgroup> region: array<Bounds, 128>;

fn combine(a: Bounds, b: Bounds) -> Bounds {
    return Bounds(min(a.low, b.low), max(a.high, b.high));
}

fn reduce_block(lane: u32, box: Bounds) {
    region[lane] = box;
    for (var stride = 64u; stride > 0u; stride >>= 1u) {
        workgroupBarrier();
        if lane < stride {
            region[lane] = combine(region[lane], region[lane + stride]);
        }
    }
}

fn before(a: vec2u, b: vec2u) -> bool {
    return a.x < b.x || (a.x == b.x && a.y < b.y);
}

const EMPTY = Bounds(vec4f(3.402823e38), vec4f(-3.402823e38));

@compute @workgroup_size(128)
fn project_sort(@builtin(global_invocation_id) gid: vec3u,
                @builtin(local_invocation_index) lane: u32,
                @builtin(workgroup_id) group: vec3u) {
    var box = EMPTY;
    var key = vec2u(0xffffffffu);
    if gid.x < job.lanes.y {
        let index = job.lanes.x + gid.x;
        let p = points[index].pos_size;
        let screen = vec4f(dot(p.xyz,u_cam.cam_right.xyz), dot(p.xyz,u_cam.cam_up.xyz),
                           dot(p.xyz,u_cam.cam_forward.xyz), p.w);
        points[index].pos_size = screen;
        box = Bounds(screen, screen);
        // For a single-point extent, carry the first point's diameter through
        // the reduction. Packing then needs no cross-lane reads of points.
        if gid.x != 0u { box.low.w = EMPTY.low.w; }
        // Descending f32::total_cmp then original paint order. The address
        // used for particle noise stays independent of the sorting key.
        let bits = bitcast<u32>(screen.z);
        key = vec2u(bits ^ select(0x7fffffffu, 0u, (bits >> 31u) != 0u), index);
    }
    nearby[lane] = key;
    reduce_block(lane, box);
    if lane == 0u { blocks[group.x] = region[0]; }

    // Each lane owns both members of one disjoint compare/exchange pair.
    for (var width = 2u; width <= 128u; width <<= 1u) {
        for (var d = width >> 1u; d > 0u; d >>= 1u) {
            workgroupBarrier();
            if lane < 64u {
                let i = (lane / d) * (2u*d) + lane % d;
                let a = nearby[i];
                let b = nearby[i+d];
                if before(b, a) == ((i & width) == 0u) {
                    nearby[i] = b;
                    nearby[i+d] = a;
                }
            }
        }
    }
    workgroupBarrier();
    if gid.x < job.lanes.y { keys[gid.x] = nearby[lane]; }
}

@compute @workgroup_size(128)
fn reduce_bounds(@builtin(local_invocation_index) lane: u32) {
    var box = EMPTY;
    let count = (job.lanes.y + 127u) / 128u;
    for (var i = lane; i < count; i += 128u) { box = combine(box, blocks[i]); }
    reduce_block(lane, box);
    storageBarrier();
    if lane == 0u { blocks[0] = region[0]; }
}

// Merge adjacent sorted runs. Every unique key has a unique output rank,
// including a short final run. No atomic append or CPU readback is involved.
@compute @workgroup_size(128)
fn merge_runs(@builtin(global_invocation_id) gid: vec3u) {
    let n = job.lanes.y;
    let i = gid.x;
    if i >= n { return; }
    let width = job.controls.z;
    let src = job.controls.w;
    let dst = n - src;
    let key = keys[src + i];
    let other = ((i / width) ^ 1u) * width;
    var l = other;
    var r = min(other + width, n);
    while l < r {
        let mid = (l + r) >> 1u;
        if before(keys[src + mid], key) { l = mid + 1u; } else { r = mid; }
    }
    let rank = (i / (2u*width)) * (2u*width) + i % width + (l - other);
    keys[dst + rank] = key;
}

@compute @workgroup_size(128)
fn pack(@builtin(global_invocation_id) gid: vec3u) {
    if gid.x >= job.lanes.y { return; }
    let box = blocks[0];
    let mid = (box.low.xyz + box.high.xyz) * 0.5;
    let center = u_cam.cam_right.xyz * mid.x + u_cam.cam_up.xyz * mid.y + u_cam.cam_forward.xyz * mid.z;
    let half = box.high.xy - mid.xy;
    let r = max(max(half.x, half.y), max(box.low.w * .5, .0001));
    let cue = job.controls.y;
    if gid.x == 0u {
        centers[cue] = vec4f(center, r);
        if job.controls.x != 0u {
            records[job.lanes.z] = vec4u(0xffffffffu, cue, 0u, 0u);
        }
    }
    // Normalize the original stream in place. The separate paint-order
    // stream names its source, cue and tile, without duplicating geometry.
    let local = job.lanes.x + gid.x;
    let point = points[local].pos_size;
    let div = job.lanes.w;
    points[local].pos_size = vec4f((point.xyz - mid) / r, point.w / (r * f32(div)));
    // Projection noise on a flat drawing must not reorder paint layers.
    let depth = box.high.z - box.low.z > r * .00001;
    let index = select(local, keys[job.controls.w + gid.x].y, depth);
    let base = job.lanes.z + job.controls.x + gid.x * div * div;
    for (var y = 0u; y < div; y++) {
        for (var x = 0u; x < div; x++) {
            records[base + y*div + x] = vec4u(index, cue, y * 4u + x, div);
        }
    }
}
