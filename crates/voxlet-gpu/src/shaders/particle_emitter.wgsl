// Stable compaction matters for alpha blending. Preserve all survivors in
// emission order before appending any new particles that fit.
struct PersistentParticle {
    pos_age: vec4<f32>,
    vel_life: vec4<f32>,
    color_start_rgba: u32,
    color_end_rgba: u32,
    size_bounce: vec2<f32>,
    physics: vec4<f32>, // gravity, drag, emissive, reserved
};

struct ParticleDrawArgs {
    vertex_count: u32,
    instance_count: u32,
    first_vertex: u32,
    first_instance: u32,
    survivors: u32,
    // [0..block_cap): survivor count before each 128-slot block.
    // [block_cap..block_cap * 5): one survivor bit per input slot.
    index_data: array<u32>,
};

struct ParticleStep {
    dt: f32,
    spawn_count: u32,
    batch_count: u32,
    seed: u32,
    capacity: u32,
    max_live: u32,
    pad0: u32,
    pad1: u32,
};

struct SpawnBatch {
    origin_speed: vec4<f32>,
    spread_life_gravity_size: vec4<f32>,
    emissive_drag_bounce: vec4<f32>,
    colors_end_index: vec4<u32>,
};

// Camera at binding 0 comes from common.wgsl. Bindings 1..3 are unused here.
@group(0) @binding(4) var<storage, read> state_in: array<PersistentParticle>;
@group(0) @binding(5) var<storage, read> draw_in: vec4<u32>;
@group(0) @binding(6) var<storage, read_write> state_out: array<PersistentParticle>;
@group(0) @binding(7) var<storage, read_write> draw_out: ParticleDrawArgs;
@group(0) @binding(8) var<uniform> params: ParticleStep;
@group(0) @binding(9) var<storage, read> batches: array<SpawnBatch>;

fn particle_random(seed: u32) -> f32 {
    var h = seed;
    h = (h ^ (h >> 16u)) * 0x7feb352du;
    h = (h ^ (h >> 15u)) * 0x846ca68bu;
    return f32((h ^ (h >> 16u)) >> 8u) / 16777216.0;
}

fn spawn_particle(index: u32) -> PersistentParticle {
    // Prefix sums allow many different bursts and continuous emission in one pass.
    var lo = 0u;
    var hi = params.batch_count - 1u;
    while (lo < hi) {
        let mid = (lo + hi) / 2u;
        if (index < batches[mid].colors_end_index.z) { hi = mid; }
        else { lo = mid + 1u; }
    }
    let batch = batches[lo];
    let seed = params.seed + index * 2u;
    let angle = particle_random(seed) * 6.2831853;
    let z = mix(1.0, cos(batch.spread_life_gravity_size.x), particle_random(seed + 1u));
    let radial = sqrt(max(0.0, 1.0 - z * z));
    let direction = vec3<f32>(cos(angle) * radial, sin(angle) * radial, z);
    var p: PersistentParticle;
    p.pos_age = vec4<f32>(batch.origin_speed.xyz, 0.0);
    p.vel_life = vec4<f32>(direction * batch.origin_speed.w, batch.spread_life_gravity_size.y);
    p.color_start_rgba = batch.colors_end_index.x;
    p.color_end_rgba = batch.colors_end_index.y;
    p.size_bounce = vec2<f32>(batch.spread_life_gravity_size.w, batch.emissive_drag_bounce.z);
    p.physics = vec4<f32>(batch.spread_life_gravity_size.z, batch.emissive_drag_bounce.y, batch.emissive_drag_bounce.x, 0.0);
    return p;
}

var<workgroup> live_counts: array<u32, 128>;

// One workgroup builds a compact index entirely on the GPU. The next dispatch
// reads it after the storage barrier, without a count readback or a CPU clock.
@compute @workgroup_size(128)
fn cs_particle_index(@builtin(local_invocation_index) lane: u32) {
    let block_cap = min(params.capacity / 128u, 128u);
    let max_live = min(params.max_live, block_cap * 128u);
    let live = min(draw_in.y, max_live);
    if (lane < block_cap) {
        let first = lane * 128u;
        var count = 0u;
        for (var sub = 0u; sub < 4u; sub++) {
            let start = first + sub * 32u;
            var mask = 0u;
            if (start < live) {
                let end = min(start + 32u, live);
                for (var i = start; i < end; i++) {
                    if (state_in[i].pos_age.w + params.dt < state_in[i].vel_life.w) {
                        mask |= 1u << (i - start);
                    }
                }
            }
            draw_out.index_data[block_cap + lane * 4u + sub] = mask;
            count += countOneBits(mask);
        }
        live_counts[lane] = count;
    }
    workgroupBarrier();
    if (lane == 0u) {
        var total = 0u;
        for (var block = 0u; block < block_cap; block++) {
            draw_out.index_data[block] = total;
            total += live_counts[block];
        }
        draw_out.vertex_count = 4u;
        draw_out.instance_count = min(max_live, total + params.spawn_count);
        draw_out.first_vertex = 0u;
        draw_out.first_instance = 0u;
        draw_out.survivors = total;
    }
}

@compute @workgroup_size(128)
fn cs_particle_step_emit(@builtin(global_invocation_id) gid: vec3<u32>) {
    let i = gid.x;
    let block_cap = min(params.capacity / 128u, 128u);
    let max_live = min(params.max_live, block_cap * 128u);
    let new_slot = draw_out.survivors + i;
    if (i < params.spawn_count && new_slot < draw_out.instance_count && new_slot < max_live) {
        state_out[new_slot] = spawn_particle(i);
    }
    let live = min(draw_in.y, max_live);
    if (i >= live) { return; }
    let word = i / 32u;
    let bit = 1u << (i % 32u);
    let mask = draw_out.index_data[block_cap + word];
    if ((mask & bit) == 0u) { return; }
    let block = i / 128u;
    var dst = draw_out.index_data[block] + countOneBits(mask & (bit - 1u));
    for (var w = block * 4u; w < word; w++) {
        dst += countOneBits(draw_out.index_data[block_cap + w]);
    }

    var p = state_in[i];
    let dt = params.dt;
    if (dt > 0.0) {
        let accel = vec3<f32>(u_cam.wind_params.xy * u_cam.wind_params.z, p.physics.x);
        var vel = (p.vel_life.xyz + accel * dt) * exp(-p.physics.y * dt);
        var pos = p.pos_age.xyz + vel * dt;
        if (pos.z < u_cam.effect_params.z) {
            pos.z = u_cam.effect_params.z;
            if (vel.z < 0.0) { vel.z = -vel.z * p.size_bounce.y; }
        }
        p.pos_age = vec4<f32>(pos, p.pos_age.w + dt);
        p.vel_life = vec4<f32>(vel, p.vel_life.w);
    }
    state_out[dst] = p;
}

struct PersistentVsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) @interpolate(flat) color: vec4<f32>,
    @location(1) @interpolate(flat) emissive_depth: vec2<f32>,
    @location(2) uv: vec2<f32>,
};

struct PersistentFsOut {
    @builtin(frag_depth) depth: f32,
    @location(0) color: vec4<f32>,
};

@vertex
fn vs_persistent_particles(@builtin(vertex_index) vertex: u32,
                           @builtin(instance_index) instance: u32) -> PersistentVsOut {
    let p = state_in[instance];
    let t = clamp(p.pos_age.w / p.vel_life.w, 0.0, 1.0);
    let size = mix(p.size_bounce.x, 0.0, t);
    let corner = vec2<f32>(f32(vertex & 1u), f32(vertex >> 1u)) - vec2<f32>(0.5);
    let pos = p.pos_age.xyz + (u_cam.cam_right.xyz * corner.x + u_cam.cam_up.xyz * corner.y) * size;
    var out: PersistentVsOut;
    out.clip_pos = u_cam.view_proj * vec4<f32>(pos, 1.0);
    out.color = mix(unpack4x8unorm(p.color_start_rgba), unpack4x8unorm(p.color_end_rgba), t);
    out.emissive_depth = vec2<f32>(p.physics.z, compute_ortho_depth(pos));
    out.uv = corner * 2.0;
    return out;
}

@fragment
fn fs_persistent_particles(in: PersistentVsOut) -> PersistentFsOut {
    // Post-composite depth-tested alpha spark (crisp glowing pixel core, zero screen-door noise holes).
    let r = length(in.uv);
    if (r > 1.08 || in.color.a <= 0.01) { discard; }
    let night = u_cam.viewport_time.w;
    let core = smoothstep(1.05, 0.18, r);
    let glow = 1.0 + in.emissive_depth.x * mix(0.22, 0.65, night);
    let hot_rgb = mix(in.color.rgb, vec3<f32>(1.0), core * in.emissive_depth.x * 0.42);
    // Subtle dark outer contrast rim in daylight so bright yellow/pink sparks stay crisp on light backdrops.
    let rim = smoothstep(0.58, 1.05, r) * (1.0 - night);
    let rgb = clamp(hot_rgb * glow * (1.0 - rim * 0.28), vec3<f32>(0.0), vec3<f32>(1.0));
    let alpha = clamp(in.color.a * smoothstep(1.08, 0.62, r), 0.0, 1.0);
    var out: PersistentFsOut;
    out.depth = in.emissive_depth.y;
    out.color = vec4<f32>(rgb, alpha);
    return out;
}
