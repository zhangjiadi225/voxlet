// The read side is also the vertex input after swapping. One invocation owns
// exactly one slot, so oversubscribed bursts can never displace a survivor.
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
    instance_count: atomic<u32>,
    first_vertex: u32,
    first_instance: u32,
    recycled: atomic<u32>, // scratch after the 16-byte indirect draw
};

struct ParticleStep {
    dt: f32,
    spawn_count: u32,
    batch_count: u32,
    seed: u32,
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

@compute @workgroup_size(128)
fn cs_particle_step_emit(@builtin(global_invocation_id) gid: vec3<u32>,
                         @builtin(num_workgroups) groups: vec3<u32>) {
    let capacity = groups.x * 128u;
    let live = min(draw_in.y, capacity);
    let i = gid.x;
    var p: PersistentParticle;
    var spawn = i >= live;
    var spawn_index = 0u;
    if (spawn) {
        spawn_index = i - live;
    } else {
        p = state_in[i];
        let dt = params.dt;
        let age = p.pos_age.w + dt;
        if (age >= p.vel_life.w) {
            // Unused slots claim [0, capacity-live). Expired slots can additionally
            // service the overflow, including when the previous frame was full.
            let free = capacity - live;
            if (params.spawn_count <= free) { return; }
            spawn_index = free + atomicAdd(&draw_out.recycled, 1u);
            spawn = true;
        } else if (dt > 0.0) {
            let accel = vec3<f32>(u_cam.wind_params.xy * u_cam.wind_params.z, p.physics.x);
            var vel = (p.vel_life.xyz + accel * dt) * exp(-p.physics.y * dt);
            var pos = p.pos_age.xyz + vel * dt;
            if (pos.z < u_cam.effect_params.z) {
                pos.z = u_cam.effect_params.z;
                if (vel.z < 0.0) { vel.z = -vel.z * p.size_bounce.y; }
            }
            p.pos_age = vec4<f32>(pos, age);
            p.vel_life = vec4<f32>(vel, p.vel_life.w);
        }
    }
    if (spawn) {
        if (spawn_index >= params.spawn_count) { return; }
        p = spawn_particle(spawn_index);
    }
    let dst = atomicAdd(&draw_out.instance_count, 1u);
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
