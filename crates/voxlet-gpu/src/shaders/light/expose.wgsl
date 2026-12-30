@group(0) @binding(3) var field: texture_2d<f32>;
@group(0) @binding(4) var trilinear: sampler;

// Reduce the HDR pyramid before display mapping. A fractional octave samples
// both neighbouring levels, including at non-power-of-two output sizes.
fn diffusion(uv: vec2f, band: vec4f) -> vec3f {
    let level = band.x;
    let d = band.zw;
    let total = textureSampleLevel(field, trilinear, uv+d, level).rgb
        + textureSampleLevel(field, trilinear, uv-d, level).rgb
        + textureSampleLevel(field, trilinear, uv+vec2f(d.x,-d.y), level).rgb
        + textureSampleLevel(field, trilinear, uv+vec2f(-d.x,d.y), level).rgb;
    return total*.25;
}

fn ray(p: vec2f, profile: vec4f) -> f32 {
    let q = rotate(p,profile.x);
    let x = abs(q.x) / profile.y;
    // smoothstep gives zero energy outside the profile. Avoid the three
    // Gaussian evaluations there, especially during the collapse.
    if x >= 1. { return 0.; }
    let y = q.y * frame.height / profile.z;
    let attenuation = (1. - smoothstep(.18,1.,x)) / (1. + 15.*x);
    return profile.w * attenuation*(.77*bell(y) + .155*bell(y/3.) + .045*bell(y/9.));
}

fn flares(p: vec2f) -> vec3f {
    var sum = vec3f(0.);
    for (var i = 0u; i < frame.flare_count; i++) {
        let d = p - frame.flares[i].center;
        let distance = length(d);
        if distance > frame.flares[i].extent { continue; }
        let glow = frame.flares[i].glow;
        var light = glow.y*bell(distance/glow.x) + glow.w*bell(distance/glow.z);
        for (var r = 0u; r < frame.flares[i].rays; r++) {
            light += ray(d, frame.flares[i].profiles[r]);
        }
        sum += frame.flares[i].color.rgb*light;
    }
    return sum;
}

fn atmosphere(p: vec2f) -> vec3f {
    let d = length(p);
    let falloff = saturate(1.28 - 1.2*dot(p,p));
    let q = rotate(p,-frame.angle);
    var haze = mix(frame.sky[0].rgb, frame.sky[1].rgb, saturate(frame.power + .5*q.x));
    haze *= bell(d/.34);
    haze += frame.sky[2].rgb*bell((q.y-.05)/.28)*bell(d/.85);
    haze += frame.sky[3].rgb*bell((q.y+.12)/.22)*bell((q.x-.28)/.46);
    if frame.radius > .0001 {
        let k = d / frame.radius;
        let penumbra = mix(frame.sky[4].rgb, frame.sky[5].rgb, smoothstep(-.9,.3,q.x/frame.radius));
        haze += penumbra*(.12*bell((k-1.)/.62) + .056*bell(q.y/.15)*bell(q.x/.67))*frame.power;
        haze *= smoothstep(.988,1.011,k);
    }
    haze += frame.sky[6].rgb*bell(d/.62) + frame.sky[7].rgb*bell(d/.41)
        + frame.sky[8].rgb*bell((d-.28)/.14);
    return frame.intensity*haze*falloff;
}

@fragment fn expose(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let uv = pos.xy / frame.view;
    let p = (uv-.5)*vec2f(frame.view.x/frame.view.y,-1.) - frame.center;
    var flux = vec3f(0.);
    // Use static uniform addresses for independent texture reads. Keep the
    // original accumulation order and fractional levels on all adapters.
    if frame.diffusion_count > 0u { flux += diffusion(uv, frame.diffusion[0]) * frame.diffusion[0].y; }
    if frame.diffusion_count > 1u { flux += diffusion(uv, frame.diffusion[1]) * frame.diffusion[1].y; }
    if frame.diffusion_count > 2u { flux += diffusion(uv, frame.diffusion[2]) * frame.diffusion[2].y; }
    if frame.diffusion_count > 3u { flux += diffusion(uv, frame.diffusion[3]) * frame.diffusion[3].y; }
    if frame.diffusion_count > 4u { flux += diffusion(uv, frame.diffusion[4]) * frame.diffusion[4].y; }
    if frame.diffusion_count > 5u { flux += diffusion(uv, frame.diffusion[5]) * frame.diffusion[5].y; }
    if frame.intensity > 0. { flux += atmosphere(p); }
    flux += flares(p);
    let light = pow(saturate(1.-exp(-flux)),vec3f(frame.response));
    let base = graded(pos.xy, true);
    // Screen blend in display space. Preserve transparent black and use the
    // brightest channel as coverage, so a transparent host can show its sky.
    let coverage = max(light.r,max(light.g,light.b));
    return finish(pos.xy, vec4f(base.rgb + light*(1.-base.rgb), base.a + coverage*(1.-base.a)));
}
