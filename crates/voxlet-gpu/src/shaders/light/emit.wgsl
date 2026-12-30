// Analytical light emitters, adapted from orbit.py and movement.py
// (c) 2026 zhangjiadi225, MIT. Evaluate each source once per sample, before
// expanding its point spread into a quad. No retained simulation or history.
@group(0) @binding(0) var<storage, read> sources: array<vec4f>;
@group(0) @binding(1) var<storage, read_write> points: array<vec4f>;

var<private> e: Emitter;
var<private> index: u32;
var<private> energy: vec3f;
var<private> diameter: f32;

fn random3(id: u32) -> vec3f {
    var n = id * vec3u(3571u, 5417u, 6949u) + vec3u(31u, 233u, 1877u);
    n = (n ^ (n >> vec3u(16u))) * 2246822519u;
    n = (n ^ (n >> vec3u(13u))) * 3266489917u;
    return vec3f(n ^ (n >> vec3u(16u))) / 4294967296.;
}

fn normalPair(s: vec2f) -> vec2f {
    return sqrt(-2. * log(max(.000001, s.x))) * heading(tau * s.y);
}

// A near stream crosses the shadow. Its far side bends up around the rim.
fn lens(a: f32, r: f32, h: f32) -> vec2f {
    let p = heading(a) * r;
    var y = p.y * frame.tilt + h;
    if (frame.radius > .0002) {
        let tip = frame.radius * (1. + .048 * sin(a + .4));
        let arc = sqrt(max(.00004, tip * tip - .61 * p.x * p.x)) - .33 * tip;
        y += smoothstep(0., .88, p.y / (frame.radius + .0002)) * arc * bell(p.x / (1.28 * frame.radius + .0001));
        y += .006 * smoothstep(0., .12, p.y) * (1. - frame.flatten);
    }
    return rotate(vec2f(p.x * (1. - .163 * p.y), y), frame.angle);
}

fn filament(track: vec4f, bias: vec3f, grain: vec3f) -> vec2f {
    let u = track.x;
    let v = track.y;
    let k = 2.*f32(index) / f32(e.range.z-1u) - 1.;
    let a = track.w + e.controls.x * (3.93 - 2.32*u + .6*bias.z) + k*(.21 + .87*v) + 2.*frame.stretch + 1.04*frame.collapse;
    let l = pow(u, 1.84);
    let jitter = normalPair(grain.xy);
    let s = 1.17 + 2.41*l + .052*sin(3.*a - 1.9*frame.time) + .014*sin(12.*a + 4.9*v - 4.*frame.time)
        + .019*sin(7.*a - 2.77*frame.time + 3.*u) + .09*bias.x + .005*jitter.x*(.72 + v*2.)
        + .17*k*(.22 + l) + .864*e.controls.y*(.5 + k);
    var r = (frame.radius*(1. - .61*frame.flatten)*s + (.223 + .434*u)*frame.stretch)*(1. - frame.collapse);
    r *= e.controls.z;
    let h = .017*bias.y*(.63 + .55*l) + .006*jitter.y*(.03 + pow(v,5.))
        + .025*l*sin(3.*a - 3.*frame.time + u*4.7) + .004*sin(11.*a - 2.*frame.time + l*8.);
    let p = lens(a,r,h*(1. - frame.flatten));
    var c = mix(e.stops[0].rgb, e.stops[1].rgb, smoothstep(.04,.41,u));
    c = mix(c, e.stops[2].rgb, smoothstep(.39,.76,u + .133*bias.x));
    c = mix(c, e.stops[3].rgb, .66*smoothstep(.8,1.,v));
    c = mix(c, e.stops[4].rgb, .63*(1. - smoothstep(0.,.25,u)));
    c = mix(c, e.stops[5].rgb, .8*frame.flatten);
    let rhythm = (.75 + .25*cos(7.*a + .5*frame.time + u*5.))*(.68 + .32*sin(13.*a - 2.*frame.time));
    let density = 1. + .8*cos(a - 1.2 + .53*frame.time);
    var lum = (.025 + 1.56*pow(track.z,4.)) * pow(max(0.,1.-k*k),1.29)*rhythm*(.55 + 2.4*pow(grain.z,5.));
    lum *= 2.27*(.55 + .44*density)*(1.18 - .69*u)*(.93 - .68*frame.flatten)*(1. - smoothstep(.68,1.22,abs(p.x)));
    energy = c * lum;
    return p;
}

fn dust(g: vec3f, f: vec3f) -> vec2f {
    let spread = normalPair(f.xy);
    let a = g.x*tau + e.controls.x*(2.45-1.33*g.y) + frame.stretch;
    let r = (.23 + g.y*.49 + .064*spread.x) * e.controls.y * (1.-frame.collapse);
    let h = (.058*spread.y + .03*sin(a*2. + frame.time*3.))*(1.-frame.flatten);
    let p = lens(a,r,h);
    var lum = (.036 + 1.71*pow(g.z,16.))*(.47 + .31*sin(frame.time*6. + 11.*spread.x));
    lum *= (1.-frame.flatten)*(1.-smoothstep(.46,.83,abs(p.x)))*smoothstep(.13,.24,r);
    energy = mix(e.stops[0].rgb,e.stops[1].rgb,smoothstep(.15,.8,g.y)) * lum;
    return p;
}

fn photons(g: vec3f, f: vec3f, group: f32) -> vec2f {
    let k = floor(group*6.);
    let a = g.x*tau + (3.32 + .23*k)*frame.time;
    let glow = 1. + .39*sin(3.*a-4.*frame.time) + .2*cos(7.*a-frame.time*6.) + .08*sin(25.*a-frame.time*9.);
    let wave = .55*sin(a*6.-frame.time*3.4+k*1.4) + .28*cos(a*11.-frame.time*2.54) + .2*sin(21.*a+1.3*k-frame.time*5.28);
    let n = normalPair(f.xy).x;
    let band = pow(g.z,6.);
    var off = (.007 + .057*pow(g.y,4.))*n + .01*wave;
    off += band*(.49 + .32*wave + .09*cos(a*2.-frame.time*4.) - .024*n)*(.7 + .33*cos(a+.7));
    let r = frame.radius*(1.004 + abs(off) + .005*sin(4.*a-4.*frame.time));
    var c = mix(e.stops[0].rgb, e.stops[1].rgb, smoothstep(.08,.84,sin(a-.73-frame.time*.45)));
    c = mix(c, e.stops[2].rgb, (1.-smoothstep(0.,.065,abs(off)))*.69);
    c = mix(c, e.stops[3].rgb, frame.flatten);
    var lum = (.044 + .255*f.z*f.z + .81*pow(random3(u32(index)+1509u).x,12.))*glow*(1.-.81*pow(g.z,3.));
    lum *= 1.63*smoothstep(.005,.067,frame.radius)*(.49 + .82*(1.-smoothstep(-.95,.14,cos(a+1.2*frame.time))));
    energy = c * lum;
    return rotate(heading(a)*vec2f(r,r*(1.-.14*frame.stretch)),frame.angle);
}

// Forward cap of the blast and the longer, faster sparks ahead of it.
fn blast(g: vec3f, f: vec3f) -> vec2f {
    let dt = e.controls.x;
    let shell = e.controls.y;
    if (e.range.y == 3u) {
        let a = g.x*tau + .2*shell;
        let r = 1.035*shell*(.98 + .017*normalPair(f.xy).x + .016*sin(a*7.+frame.time*8.) + .055*pow(g.y,5.));
        let belt = (.086+1.24*pow(g.z,7.))*(.53+.45*cos(8.*a-6.*frame.time))*(.18+.82*shell);
        energy = mix(e.stops[0].rgb,e.stops[1].rgb,smoothstep(.15,.65,dt))*belt;
        return rotate(heading(a)*r*vec2f(1.,.72+.028*sin(a*5.)+.055*g.z*g.z*g.z),.05);
    }
    let k = f32(index%e.range.w)/f32(e.range.w-1u);
    let a = g.x*tau + .27*shell + .06*g.z;
    let r = shell*(.06+pow(g.y,.48))*(1.+.5*pow(g.z,7.));
    let lum = (.021+pow(.76+.24*f.y,12.)*3.)*(.34+.55*g.z)*(1.-k)*(1.-k)*1.52;
    energy = lum*mix(e.stops[0].rgb,e.stops[1].rgb,min(1.,dt+.5*f.x*f.x));
    return heading(a)*r*vec2f(1.,.87)*(1.-.14*k*(.42+.9*g.z));
}

// Accelerating radial spray with bilateral anisotropy.
fn fan(g: vec3f, f: vec3f) -> vec2f {
    let dt = e.controls.x;
    let q = e.controls.y;
    let a = tau*g.x;
    let bend = sin(5.*a-2.*q)*.047+sin(2.*a)*.31;
    let phi = a+min(1.,dt*2.)*bend-.45*(1.-q);
    let reach = (.056+.59*pow(g.y,.78)+.005*normalPair(f.xy).x+.113*f.z*f.z+pow(f.z,8.)*dt*.32)*q;
    let form = 1.+sin(a*8.+9.*g.z)*.035;
    let width = .31+.48*smoothstep(.025,.74,abs(cos(a)));
    let c = mix(e.stops[0].rgb,e.stops[1].rgb,smoothstep(.14,.73,f.z+.16*sin(a*4.)-.15));
    var lum = (.021+.49*pow(g.z,10.))*(.55+.45*cos(8.*a-3.*frame.time+2.*g.y));
    lum *= min(1.,1.41-g.y*g.y*g.y)*(.48+.38*abs(cos(a)))*(.60+.4*q);
    energy = c*lum;
    return heading(phi)*vec2f(1.,width)*form*reach;
}

fn stars(g: vec3f, f: vec3f) -> vec2f {
    let u = e.controls.x;
    let z = pow(f.x,2.85);
    let a = g.x*tau+.035*sin(2.*u+g.z*tau)+.11*z*cos(u+7.*f.y);
    let p = heading(a)*sqrt(g.y)*1.12+vec2f(.034*cos(u),.085*sin(u))*z-frame.center;
    let d = max(length(p),.012);
    let drag = e.controls.y*pow(frame.radius/(d+.034),1.54);
    var r = .5*(sqrt(d*d+4.*frame.radius*frame.radius)+d);
    r += e.controls.z*(.41+z);
    var light = (.007+.57*pow(g.z,15.))*(.47+.32*sin(f.y*51.+u*3.))*(.37+.72*z);
    if (f.x > .994) {
        diameter = max(2.,frame.view.y*.009);
        light *= 4.*smoothstep(.39,.95,r);
    }
    energy = mix(e.stops[0].rgb,e.stops[1].rgb,smoothstep(.46,.94,f.y))*light;
    return rotate(p/d,.081*drag+e.controls.w*bell(d/.54))*r;
}

// Each sampled source point releases a group of sparks, each with a short
// analytic history. They follow the same deflection as the distant disc.
fn trace(anchor: vec2f, g: vec3f, f: vec3f) -> vec2f {
    let k = f32(index%e.range.w) / f32(e.range.w-1u);
    let age = e.controls.x;
    let time = age - e.controls.y*k;
    let jitter = normalPair(g.xy);
    var source = anchor + jitter*.021;
    let a = atan2(source.y,source.x);
    let d = min(1.,length(source)/.72);
    var lum = (.042+2.*pow(g.z,5.))*pow(max(0.,1.-k),1.6)*(.56+3.7*bell(k/.035));
    if (index%e.range.w < 2u) {
        let core = index%e.range.w == 0u;
        diameter = max(2.,(select(.011,.0033,core))*frame.view.y);
        lum *= select(.048,1.24,core);
    }
    let gold = e.stops[2].rgb;
    var c = mix(e.stops[0].rgb,e.stops[1].rgb,smoothstep(.27,.58,d));
    c = mix(c,gold,smoothstep(.46,.99,d+.29*f.y));
    if e.range.y == 5u {
        let born = 1.15*(1.-d)+.18*f.x+.074*sin(15.*source.y+6.*source.x);
        let u = smoothstep(born,born+1.17+.39*d,time);
        let spin = u*(2.38+1.2*clamp((time-.405)/1.7,0.,1.)+.3*d+.08*f.x);
        let bend = smoothstep(.32,1.,u);
        let drift = smoothstep(0.,.47,u)*(1.-smoothstep(.56,1.,u));
        let stream = (.3+d*.68)*.74+f.y*.25;
        let phi = a+spin+bend*bend*(3.65*(time-1.855)*(1.61-stream)+f.y*.22+pow(f.z,5.)*2.);
        let r = mix(length(source),.18+.265*stream*stream+.045*pow(f.z,6.),u)+.10*drift*stream;
        let scattered = rotate(source,spin)+.16*drift*heading(a+spin);
        var p = mix(scattered,lens(phi,r,.023*jitter.y),smoothstep(.005,.98,u));
        p.y += (.022*jitter.x+.024*sin(source.x*16.+(frame.time-e.controls.y*k)*6.))*drift;
        p *= vec2f(1.)-vec2f(.074,.242)*smoothstep(-.05,.645,time)*(1.-smoothstep(.775,1.605,time));
        let lift = bell((time-.105-d*.38)/.124);
        let intensity = smoothstep(born-.15,born+.19,time)*(1.-smoothstep(1.315,2.165,age));
        var moving = mix(c, mix(e.stops[3].rgb,e.stops[4].rgb,smoothstep(.53,.97,stream)),u*.84);
        moving = mix(moving,e.stops[4].rgb,.51*smoothstep(.2,.86,f.x));
        energy = mix(moving,e.stops[5].rgb,f.z*f.z*.61)*lum*(intensity+lift*.17);
        return p;
    }
    let lag = .236*d+.121*pow(f.y,4.);
    let u = smoothstep(lag,lag+.61+.21*f.z,time);
    let spring = smoothstep(-.005,.31+lag*.34,time)*(1.-smoothstep(.295+lag,.975+lag,time));
    let phi = a-.65*spring+.29*sin(d*7.+frame.time-e.controls.y*k)*spring;
    let reach = (.042+.37*d+.15*f.y)*spring;
    let fire = bell((time-.764-d*.57)/.122);
    let birth = bell((time-.351-d*.68)/.184);
    source *= vec2f(.93-.23*bell((time-.915)/.31),.94-.19*bell((time-.755)/.28));
    let p = u*rotate(source,-.45*(1.-u)) + heading(phi)*reach*(1.-.76*u) + .042*sin(3.14159*u)*jitter;
    let fade = .72*(1.-smoothstep(.8,1.,u))+.28*(1.-smoothstep(.885,1.495,age));
    let warm = mix(c,gold,min(1.,.48+birth+.49*fire));
    energy = mix(e.stops[4].rgb,warm,smoothstep(.145,.545,age))*lum*(.55+2.13*birth+.93*fire);
    energy *= smoothstep(.075,.355,time)*fade;
    return p;
}

@compute @workgroup_size(128)
fn emit(@builtin(global_invocation_id) gid: vec3u) {
    let point = gid.x;
    if point >= frame.point_count { return; }
    var layer = 0u;
    var start = 0u;
    loop {
        let end = frame.emitters[layer].range.x;
        if point < end { break; }
        start = end;
        layer++;
    }
    e = frame.emitters[layer];
    let local = point - start;
    index = local % (e.range.z * e.range.w);
    diameter = 2.;
    let id = local / e.range.w + e.seed;
    let g = random3(id);
    let f = random3(id+31897u);
    var p: vec2f;
    switch e.range.y {
        case 0u: {
            let offset = (local/e.range.z)*2u;
            p = filament(sources[offset],sources[offset+1u].xyz,g);
        }
        case 1u: { p = dust(g,f); }
        case 2u: { p = photons(g,f,random3(id+51517u).x); }
        case 3u,4u: { p = blast(g,f); }
        case 5u,8u: {
            let offset = frame.anchor_offset + local / (e.range.z * e.range.w);
            p = trace(sources[offset].xy,g,f);
        }
        case 6u: { p = fan(g,f); }
        default: { p = stars(g,f); }
    }
    let scale = frame.view.y / frame.height;
    let clip = 2.*(p + frame.center)*vec2f(frame.view.y/frame.view.x,1.);
    points[2u*point] = vec4f(clip, diameter/frame.view);
    points[2u*point+1u] = vec4f(energy*e.gain*select(scale*scale,1.,diameter>2.),0.);
}
