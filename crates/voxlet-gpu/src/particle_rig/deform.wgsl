// Single-pass two-layer inverse deformation and local ink compositing shader.
// Matches CPU byte-space premultiplied-alpha bilinear semantics (ref/sampler.py).

struct RigDims {
    canvas: vec4<u32>, // x: width, y: height, z: step, w: global_grid_nx
    region: vec4<u32>, // x: local.x, y: local.y, z: local.w, w: local.h
};

struct GridTap {
    i00: u32,
    i10: u32,
    i01: u32,
    i11: u32,
    fx: f32,
    fy: f32,
};

@group(0) @binding(0) var<uniform> dims: RigDims;
@group(0) @binding(1) var<storage, read> source_rgba: array<u32>;
@group(0) @binding(2) var<storage, read> outer_grid: array<vec2<f32>>;
@group(0) @binding(3) var<storage, read> inner_grid: array<vec2<f32>>;
@group(0) @binding(4) var<storage, read> ink_layer: array<vec4<f32>>;
@group(0) @binding(5) var output_tex: texture_storage_2d<rgba8unorm, write>;

fn unpack_rgba8(word: u32) -> vec4<f32> {
    return vec4<f32>(
        f32(word & 0xffu),
        f32((word >> 8u) & 0xffu),
        f32((word >> 16u) & 0xffu),
        f32((word >> 24u) & 0xffu),
    );
}

fn grid_dim(extent: u32, gstep: u32) -> u32 {
    if (extent == 0u || gstep == 0u) {
        return 0u;
    }
    return (extent - 1u + gstep - 1u) / gstep + 1u;
}

fn grid_tap(rel: vec2<f32>, gstep: u32, nx: u32, ny: u32) -> GridTap {
    let fstep = f32(gstep);
    let gx = clamp(rel.x / fstep, 0.0, f32(nx - 1u));
    let gy = clamp(rel.y / fstep, 0.0, f32(ny - 1u));
    let x0 = u32(floor(gx));
    let y0 = u32(floor(gy));
    let x1 = min(x0 + 1u, nx - 1u);
    let y1 = min(y0 + 1u, ny - 1u);
    return GridTap(
        y0 * nx + x0,
        y0 * nx + x1,
        y1 * nx + x0,
        y1 * nx + x1,
        gx - f32(x0),
        gy - f32(y0),
    );
}

fn eval_outer(p: vec2<f32>) -> vec2<f32> {
    let gstep = dims.canvas.z;
    let nx = dims.canvas.w;
    let ny = grid_dim(dims.canvas.y, gstep);
    if (gstep == 0u || nx == 0u || ny == 0u) {
        return vec2<f32>(0.0);
    }
    let tap = grid_tap(p, gstep, nx, ny);
    let top = mix(outer_grid[tap.i00], outer_grid[tap.i10], tap.fx);
    let bot = mix(outer_grid[tap.i01], outer_grid[tap.i11], tap.fx);
    return mix(top, bot, tap.fy);
}

fn eval_inner_local(rel: vec2<f32>) -> vec2<f32> {
    let gstep = dims.canvas.z;
    let nx = grid_dim(dims.region.z, gstep);
    let ny = grid_dim(dims.region.w, gstep);
    if (gstep == 0u || nx == 0u || ny == 0u) {
        return vec2<f32>(0.0);
    }
    let tap = grid_tap(rel, gstep, nx, ny);
    let top = mix(inner_grid[tap.i00], inner_grid[tap.i10], tap.fx);
    let bot = mix(inner_grid[tap.i01], inner_grid[tap.i11], tap.fx);
    return mix(top, bot, tap.fy);
}

fn unpremul_round(rgb_acc: vec3<f32>, a_acc: f32) -> vec4<f32> {
    let a_u8 = clamp(round(a_acc), 0.0, 255.0);
    if (a_u8 > 0.0) {
        let rgb_u8 = clamp(round(rgb_acc / a_acc), vec3<f32>(0.0), vec3<f32>(255.0));
        return vec4<f32>(rgb_u8, a_u8);
    }
    return vec4<f32>(0.0);
}

fn fetch_source(cx: i32, cy: i32) -> vec4<f32> {
    let w = i32(dims.canvas.x);
    let h = i32(dims.canvas.y);
    if (cx < 0 || cx >= w || cy < 0 || cy >= h) {
        return vec4<f32>(0.0);
    }
    return unpack_rgba8(source_rgba[u32(cy) * dims.canvas.x + u32(cx)]);
}

fn bilinear_source(pos: vec2<f32>) -> vec4<f32> {
    let w = dims.canvas.x;
    let h = dims.canvas.y;
    if (!(pos.x > -1.0 && pos.x < f32(w) && pos.y > -1.0 && pos.y < f32(h))) {
        return vec4<f32>(0.0);
    }
    let ix = i32(floor(pos.x));
    let iy = i32(floor(pos.y));
    let fx = pos.x - f32(ix);
    let fy = pos.y - f32(iy);
    if (fx == 0.0 && fy == 0.0) {
        return fetch_source(ix, iy);
    }

    let omx = 1.0 - fx;
    let omy = 1.0 - fy;
    let iw = i32(w);
    let ih = i32(h);
    var a_acc = 0.0;
    var rgb_acc = vec3<f32>(0.0);

    for (var k = 0u; k < 4u; k = k + 1u) {
        let ox = k & 1u;
        let oy = k >> 1u;
        let weight = select(omx, fx, ox != 0u) * select(omy, fy, oy != 0u);
        if (weight <= 0.0) {
            continue;
        }
        let cx = ix + i32(ox);
        let cy = iy + i32(oy);
        if (cx < 0 || cx >= iw || cy < 0 || cy >= ih) {
            continue;
        }
        let pix = unpack_rgba8(source_rgba[u32(cy) * w + u32(cx)]);
        let wa = weight * pix.a;
        a_acc = a_acc + wa;
        rgb_acc = rgb_acc + wa * pix.rgb;
    }

    return unpremul_round(rgb_acc, a_acc);
}

fn eval_intermediate(qx: i32, qy: i32) -> vec4<f32> {
    let w = dims.canvas.x;
    let h = dims.canvas.y;
    if (qx < 0 || qx >= i32(w) || qy < 0 || qy >= i32(h)) {
        return vec4<f32>(0.0);
    }
    let ux = u32(qx);
    let uy = u32(qy);
    let local_x = dims.region.x;
    let local_y = dims.region.y;
    let local_w = dims.region.z;
    let local_h = dims.region.w;

    // Outside local region: static source texel with no inner warp or ink overlay.
    if (
        local_w == 0u || local_h == 0u ||
        ux < local_x || (ux - local_x) >= local_w ||
        uy < local_y || (uy - local_y) >= local_h
    ) {
        return unpack_rgba8(source_rgba[uy * w + ux]);
    }

    let lx = ux - local_x;
    let ly = uy - local_y;
    let disp = eval_inner_local(vec2<f32>(f32(lx), f32(ly)));
    let base_rgba = bilinear_source(vec2<f32>(f32(qx), f32(qy)) + disp);

    if (base_rgba.a > 0.0) {
        let ink = ink_layer[ly * local_w + lx];
        let rgb = clamp(
            round(ink.rgb + base_rgba.rgb * (1.0 - ink.a)),
            vec3<f32>(0.0),
            vec3<f32>(255.0),
        );
        return vec4<f32>(rgb, base_rgba.a);
    }
    return base_rgba;
}

@compute @workgroup_size(8, 8)
fn deform(@builtin(global_invocation_id) gid: vec3<u32>) {
    let w = dims.canvas.x;
    let h = dims.canvas.y;
    if (gid.x >= w || gid.y >= h) {
        return;
    }

    let p = vec2<f32>(f32(gid.x), f32(gid.y));
    let pos = p + eval_outer(p);

    var rgba = vec4<f32>(0.0);
    if (pos.x > -1.0 && pos.x < f32(w) && pos.y > -1.0 && pos.y < f32(h)) {
        let ix = i32(floor(pos.x));
        let iy = i32(floor(pos.y));
        let fx = pos.x - f32(ix);
        let fy = pos.y - f32(iy);
        if (fx == 0.0 && fy == 0.0) {
            rgba = eval_intermediate(ix, iy);
        } else {
            let omx = 1.0 - fx;
            let omy = 1.0 - fy;
            let iw = i32(w);
            let ih = i32(h);
            var a_acc = 0.0;
            var rgb_acc = vec3<f32>(0.0);

            for (var k = 0u; k < 4u; k = k + 1u) {
                let ox = k & 1u;
                let oy = k >> 1u;
                let weight = select(omx, fx, ox != 0u) * select(omy, fy, oy != 0u);
                if (weight <= 0.0) {
                    continue;
                }
                let cx = ix + i32(ox);
                let cy = iy + i32(oy);
                if (cx < 0 || cx >= iw || cy < 0 || cy >= ih) {
                    continue;
                }
                let pix = eval_intermediate(cx, cy);
                let wa = weight * pix.a;
                a_acc = a_acc + wa;
                rgb_acc = rgb_acc + wa * pix.rgb;
            }

            rgba = unpremul_round(rgb_acc, a_acc);
        }
    }

    textureStore(output_tex, gid.xy, rgba / 255.0);
}
