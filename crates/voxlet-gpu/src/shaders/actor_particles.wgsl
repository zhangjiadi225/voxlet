// Particle coordinates are measured in projected actor radii. The original Z
// stays in camera space so the same choreography works on cards and shells.
@group(1) @binding(0) var<storage, read> clocks: array<vec2f>;
struct ActorSample {
    pos_size: vec4f,
    packed: vec4u,
}
@group(1) @binding(1) var<storage, read> actor_points: array<ActorSample>;
@group(1) @binding(2) var<storage, read> actor_bounds: array<vec4f>;

const TAU = 6.283185307;
const GOLD = vec3f(1., .68, .26);
const ICE = vec3f(.18, .83, 1.);
const PEARL = vec3f(1., .96, .83);

fn spin(v: vec2f, angle: f32) -> vec2f {
    let c = cos(angle);
    let s = sin(angle);
    return vec2f(c*v.x - s*v.y, s*v.x + c*v.y);
}

fn bell(x: f32) -> f32 { return exp(-x*x); }

// Integer seeds are independent of camera, time and draw order.
fn grain(id: u32) -> f32 {
    var n = id * 747796405u + 2891336453u;
    n = ((n >> ((n >> 28u) + 4u)) ^ n) * 277803737u;
    return f32((n >> 22u) ^ n) * (1. / 4294967296.);
}

struct Pose {
    pos: vec3f,
    light: f32,
    opacity: f32,
    tint: vec3f,
}

fn disc_angle(t: f32) -> f32 {
    return (.36*cos((t - .298)*11.8) + .06) * (1. - smoothstep(.53,.59,t));
}

fn horizon(t: f32) -> f32 {
    return (.42 + .06*smoothstep(.35,.54,t)) * smoothstep(.16,.37,t) * (1. - smoothstep(.495,.59,t));
}

fn eclipse(p: vec3f, t: f32, g: vec3f) -> Pose {
    // First lift the outer contour, then shear it into faster inner orbits.
    let d = min(length(p.xy),1.);
    let start = .107 + .13*(1.-d) + .018*g.x + .008*sin(12.*p.y + 7.*p.x);
    let release = smoothstep(start,start+.153,t);
    let cut = smoothstep(.53,.59,t);
    let seal = smoothstep(.569,.617,t);
    let orbit = .48 + .83*pow(.24 + .53*d + .23*g.y,2.) + .13*pow(g.x,7.);
    let phase = atan2(p.y,p.x + .00001) + (t-start)*(7. + 10./orbit) + g.z*1.3;
    let x = cos(phase)*orbit;
    let z = sin(phase)*orbit;
    let radius = horizon(t);
    let tilt = .23 + .135*cos((t-.35)*13.95);
    let lens = smoothstep(0.,.36,z) * sqrt(max(0., radius*radius - .57*x*x));
    let height = tilt*z + .79*lens + (g.x-.5)*(.035 + .12*pow(g.z,5.)) + .022*sin(phase*3. + orbit*12.);
    let ring = spin(vec2f(x*(1.-z*.07), height*(1.-cut)),disc_angle(t));
    let wound = spin(p.xy, release*release*3.4) * (1. + .34*sin(3.14159*release));
    let collected = mix(vec3f(wound,p.z),vec3f(ring,z*(1.-cut)),release) * (1.-seal);
    // Hold a dark beat. Let a handful of fast particles escape the returning
    // silhouette; the rest follow a curling wave from the centre out.
    let lag = .034*d + .016*pow(g.y,4.);
    let arrive = smoothstep(.634 + lag,.81 + lag,t);
    let shock = smoothstep(.632,.685,t)*(1.-smoothstep(.684,.82,t));
    let plume = spin(vec2f(1.,0.),TAU*g.z + 1.3*arrive) * shock * (.08 + 1.37*pow(g.x,9.));
    let opened = spin(p.xy, (1.-arrive)*1.7) * (arrive + .23*shock) + plume;
    let pos = collected + vec3f(opened, p.z*arrive + (g.y-.5)*shock);
    let opacity = (1. - smoothstep(.595,.615,t)) + smoothstep(.634,.657,t);
    let back = smoothstep(0.,.21,z) * (1.-smoothstep(radius*.83,radius+.001,length(ring))) * release;
    let color = mix(GOLD, ICE, smoothstep(.68,.88,orbit + .23*g.z));
    let light = max(release * (1.-arrive), .87*bell((t-start)/.032));
    return Pose(pos,light,opacity*(1.-back),mix(color,PEARL,max(cut*.85,shock)));
}

fn transit(p: vec3f, t: f32, g: vec3f, room: f32) -> Pose {
    // A travelling release front leaves two readable silhouettes with a
    // braided stream suspended between them. Reverse the flow on the way home.
    let u = 1. - abs(t*2. - 1.);
    let open = smoothstep(0.,.24,u);
    let span = clamp(room*.57,.25,1.52);
    let scale = mix(1.,clamp(room*.34,.25,.72),open);
    let column = clamp(.5 - .5*p.x,0.,1.);
    let start = .19 + .32*column + .048*g.z + .04*sin(5.*p.y);
    let v = smoothstep(start,start+.37,u);
    let wave = 4.*v*(1.-v);
    let lane = floor(g.x*5.);
    let phase = TAU*(1.28*v + lane*.2 - u*.45) + .3*(g.y-.5);
    let width = (.095 + .11*g.x + .28*pow(g.z,9.)) * wave;
    let shift = vec2f((2.*v-1.)*span*open, (.32*sin(TAU*v) + width*cos(phase))*min(1.,room));
    let local = p * scale * (1.-.94*wave);
    let pos = local + vec3f(shift, width*sin(phase));
    let color = select(vec3f(.15,.98,.91),GOLD,lane == 2. || g.y > .94);
    let rim = bell((u-start)/.033) + bell((u-start-.37)/.033);
    return Pose(pos,max(wave,.84*rim),1.,mix(color,PEARL,.6*rim));
}

fn pose(p: vec3f, kind: f32, t: f32, g: vec3f, room: f32) -> Pose {
    if kind == 0. { return eclipse(p,t,g); }
    if kind == 1. { return transit(p,t,g,room); }
    let u = 1.-abs(2.*t-1.);
    let d = length(p.xy);
    let radial = p.xy / max(.001,d);
    let pulse = .5 - .5*cos(t*TAU);
    if kind == 2. { // Ripple: two concentric fronts with a raised lip.
        let x = d - (t*2.25-.23);
        let crest = bell(x/.125) - .51*bell((x-.21)/.15);
        return Pose(p + vec3f(radial*.18,-.29)*crest,abs(crest),1.,mix(ICE,PEARL,abs(crest)));
    }
    if kind == 3. { // Wind: a ragged edge curls into separate filaments.
        let front = .07 + .21*(1.-p.x) + .13*g.x;
        let v = smoothstep(front,front+.42,u);
        let phase = 4.*p.y + 5.*v + floor(g.z*6.)*.43;
        let arc = vec3f(1.1+.71*g.y, .54+.36*sin(phase),.26*cos(phase));
        return Pose(p + arc*v, sin(v*3.14159),1.-smoothstep(.47,1.,v),mix(GOLD,PEARL,g.z));
    }
    if kind == 4. { // Sand: collapse from below and skip along a shallow dune.
        let start = .08+.2*(p.y+1.)+.16*g.x;
        let v = clamp((u-start)/.31,0.,1.);
        let x = p.x*.83 + (g.y-.5)*.64;
        let floor_y = -.99 + (.29-.16*abs(x))*g.z;
        let bounce = max(0.,sin(33.*(u-start-.31))) * bell((u-start-.36)/.09);
        let pos = mix(p,vec3f(x,floor_y+.085*bounce,p.z*.6),v*v);
        return Pose(pos,v,1.,mix(vec3f(.74,.35,.13),PEARL,g.y));
    }
    if kind == 5. { // Levitate: low-frequency drift with a lighter upper fringe.
        let a = TAU*(g.z+t);
        let lift = pow(g.x,3.) * pulse;
        let pos = p + vec3f(.24*cos(a),.78+.21*sin(a),.35*sin(a))*lift + vec3f(0.,.13*pulse,0.);
        return Pose(pos,lift,1.,mix(ICE,PEARL,g.y));
    }
    if kind == 6. { // Scan: disassemble under a narrow luminous reading plane.
        let y = u*2.8-1.4;
        let v = smoothstep(-.22,.19,y-p.y);
        let edge = bell((p.y-y)/.094);
        let pos = p + vec3f((g.x-.5)*.05,(g.y-.5)*.31,0.) * v;
        return Pose(pos, max(edge,.62*v), 1.-.83*v, mix(ICE,PEARL,edge));
    }
    // Breathe: retain the outline, with a slight delay towards the extremities.
    let breath = pulse*(.73+.27*cos(TAU*t-d*3.));
    return Pose(p*(1.+.088*breath),breath*(.2+.35*g.x),1.,mix(ICE,PEARL,g.z));
}

struct ParticleVertex {
    @builtin(position) clip: vec4f,
    @location(0) uv: vec2f,
    @location(1) @interpolate(flat) color: vec4f,
    @location(2) @interpolate(flat) style: vec4f,
}

fn project(world: vec3f, delta: vec2f) -> vec4f {
    let v = u_cam.view_proj * vec4f(world,1.);
    let offset = delta * (vec2f(2.) / u_cam.viewport_time.xy) * v.w;
    return vec4f(v.xy + offset, compute_ortho_depth(world)*v.w, v.w);
}

@vertex
fn vertex(@builtin(vertex_index) i: u32, @location(0) record: vec4u) -> ParticleVertex {
    let cue = clocks[record.y];
    let bounds = actor_bounds[record.y];
    var corners = array<vec2f,6>(vec2f(-1.,-1.),vec2f(1.,-1.),vec2f(-1.,1.),
                                  vec2f(-1.,1.),vec2f(1.,-1.),vec2f(1.,1.));
    let q = corners[i];
    let t = cue.y;
    let r = bounds.w;
    let right = u_cam.cam_right.xyz;
    let up = u_cam.cam_up.xyz;
    let forward = u_cam.cam_forward.xyz;
    let px = r/max(.00001,u_cam.cam_forward.w);
    let room = max(0.,u_cam.cam_right.w - abs(dot(bounds.xyz-u_cam.cam_origin.xyz,right))) / r;
    if record.x == 0xffffffffu {
        var uv = q * vec2f(1.8,1.75);
        if cue.x == 1. { uv = q * vec2f(clamp(room*.57,.25,1.52),.77); }
        if cue.x == 6. { uv = q * vec2f(1.18,.19) + vec2f(0.,(1.-abs(2.*t-1.))*2.8-1.4); }
        let world = bounds.xyz + (right*uv.x + up*uv.y) * r;
        return ParticleVertex(project(world, vec2f(0.)), uv, vec4f(0.), vec4f(t,cue.x,room,1.));
    }
    let point = actor_points[record.x];
    let color = unpack4x8unorm(point.packed.x);
    let tile = vec2f(f32(record.z % 4u), f32(record.z / 4u));
    let offset = (tile + .5 - .5 * f32(record.w)) * point.pos_size.w;
    let src = vec4f(point.pos_size.xy + offset, point.pos_size.zw);
    let id = (point.packed.y * 16u + record.z) * 3u;
    let g = vec3f(grain(id),grain(id+1u),grain(id+2u));
    let now = pose(src.xyz,cue.x,t,g,room);
    let world = bounds.xyz + (right*now.pos.x + up*now.pos.y + forward*now.pos.z)*r;
    // Analytic shutter interval. Seeking, reverse playback and parallel views
    // produce the same tail as a forward draw at the same phase.
    let prev = pose(src.xyz,cue.x,max(t-.004,0.),g,room);
    let velocity = (now.pos.xy-prev.pos.xy)*px;
    let speed = length(velocity);
    let dir = select(vec2f(1.,0.), velocity/max(.0001,speed),speed>.0001);
    let hot = now.light;
    let twinkle = pow(max(0.,cos(g.z*TAU+39.*t)),8.)*smoothstep(.94,1.,g.y)*hot;
    let grain_px = clamp(src.w*px,.95,max(px*.17,2.));
    let radius = mix(.85*grain_px,clamp(.55*grain_px,.88,2.8)*(.8+.45*g.x),hot);
    let tail = min(speed, min(px*.32,28.))*smoothstep(.02,.42,hot);
    let halo = 1. + hot + 2.4*twinkle;
    let uv = vec2f(q.x*halo + (q.x-1.)*.5*tail/radius, q.y*halo);
    // Flatten extinguished quads before rasterization during the dark beat.
    let delta = radius*(dir*uv.x + vec2f(-dir.y,dir.x)*uv.y)*step(.002,now.opacity);
    let rgb = mix(color.rgb, now.tint, hot*(.66+.33*g.x));
    let alpha = color.a*now.opacity*(1.-hot*.33*g.z);
    return ParticleVertex(project(world,delta),uv,vec4f(rgb,alpha),vec4f(hot,tail/radius,twinkle,0.));
}

// One camera-facing quad per eclipse. A dark core, two thin rims and a
// diffracted band give the stellar disk a silhouette even on a bright stage.
fn corona(uv: vec2f, t: f32) -> vec4f {
    let v = spin(uv,-disc_angle(t));
    let r = length(v);
    let radius = horizon(t);
    let a = atan2(v.y,v.x+.00001);
    let alive = smoothstep(.12,.34,t)*(1.-smoothstep(.53,.598,t));
    let d = r - radius;
    let rim = bell(d/.012) + .42*bell((d-.025)/.043) + .15*bell(d/.15);
    let sparks = .66+.34*cos(a*3.-t*23.+.26*sin(a*17.+t*37.));
    let shadow = 1.-smoothstep(-.018,.002,d);
    let arc = abs(v.y-.12*sin(v.x*2.1)*(1.-smoothstep(.51,.59,t)));
    let disk = bell(arc/.105)*bell(v.x/1.12);
    let heat = mix(ICE,GOLD,smoothstep(-.58,.23,v.x));
    let atmosphere = (.28*disk + .08*bell(r/1.05))*(1.-shadow);
    let rim_rgb = mix(heat,PEARL,bell(d/.013)) * (rim*sparks+atmosphere);
    let base = alive * (shadow + rim*sparks + atmosphere);
    let flash = bell((t-.646)/.014);
    let line = bell((t-.586)/.024) + flash;
    let flare = line * (bell(uv.y/.009) + .29*bell(uv.y/.033)) * bell(uv.x/1.26);
    let ring = bell((r - max(0.,t-.64)*13.)/.036)*bell((t-.693)/.055);
    let rays = pow(abs(cos(a*12. + sin(a*15.))),14.) * bell((t-.67)/.038)*bell(r/.98);
    let burst = flash*(1.7*bell(r/.38)+.37*bell(r/.92)) + .35*ring + .24*rays;
    let fade = 1.-smoothstep(1.48,1.74,r);
    let energy = base + flare + burst;
    let rgb = (alive*rim_rgb + PEARL*flare + mix(ICE,PEARL,flash)*burst)/max(.0001,energy);
    return vec4f(rgb,clamp(energy*fade,0.,1.));
}

// The thread centre follows the same helices as the flying particles. The
// travelling envelope keeps both resting silhouettes free of decoration.
fn filament(uv: vec2f, t: f32, room: f32) -> vec4f {
    let u = 1.-abs(t*2.-1.);
    let v = .5 + .5*uv.x/clamp(room*.57,.25,1.52);
    let wave = 4.*v*(1.-v);
    let life = smoothstep(.20,.40,u)*(1.-smoothstep(.72,.94,u));
    let envelope = life*wave*bell((u-.345-.37*v)/.19);
    let y = .32*sin(TAU*v);
    let phase = TAU*(1.28*v-u*.45);
    let cyan = uv.y - (y + wave*.105*cos(phase))*min(1.,room);
    let gold = uv.y - (y + wave*.2*cos(phase+.4*TAU))*min(1.,room);
    let a = .46*bell(cyan/.009) + .16*bell(cyan/.058) + .08*bell(cyan/.16);
    let b = .62*bell(gold/.008) + .21*bell(gold/.044);
    return vec4f(mix(ICE,GOLD,b/max(.0001,a+b)), min(1.,(a+b)*envelope));
}

fn scan_beam(uv: vec2f, t: f32) -> vec4f {
    let y = (1.-abs(2.*t-1.))*2.8-1.4;
    let d = uv.y-y;
    let envelope = (1.-smoothstep(.90,1.18,abs(uv.x)))*(1.-smoothstep(.98,1.33,abs(y)));
    let core = bell(d/.012);
    return vec4f(mix(ICE,PEARL,core),envelope*(.7*core+.23*bell(d/.08)));
}

@fragment
fn fragment(in: ParticleVertex) -> @location(0) vec4f {
    if in.style.w > .5 {
        if in.style.y == 1. { return filament(in.uv,in.style.x,in.style.z); }
        if in.style.y == 6. { return scan_beam(in.uv,in.style.x); }
        return corona(in.uv,in.style.x);
    }
    let hot = in.style.x;
    let tail = in.style.y;
    let glint = in.style.z;
    let uv = in.uv;
    let along = clamp(-uv.x,0.,tail);
    let taper = 1.-along/(tail+.001);
    let d = length(vec2f(uv.x+along,uv.y)) / (.55+.45*taper);
    let body = 1.-smoothstep(.59,1.,d);
    let glow = bell(d/.53) + .24*bell(d/1.24);
    let rays = (bell(uv.y/.14)*bell(uv.x/2.) + bell(uv.x/.14)*bell(uv.y/1.7))*glint;
    let alpha = in.color.a * (mix(body,glow,hot)*taper + rays);
    if alpha < .003 { discard; }
    let rgb = mix(in.color.rgb,vec3f(1.), clamp(.46*hot*bell(d/.34) + rays,0.,1.));
    return vec4f(rgb,min(alpha,1.));
}
