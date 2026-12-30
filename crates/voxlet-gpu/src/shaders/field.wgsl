// Source and destination address the same lane on every seek. No integration
// over previous frames or browser clocks, including motion around a joint.
struct FieldPoint { start: vec4f, finish: vec4f }
@group(1) @binding(0) var<storage, read> field_points: array<FieldPoint>;
struct Field {
    @location(0) ax: vec4f, @location(1) ay: vec4f, @location(2) az: vec4f,
    @location(3) bx: vec4f, @location(4) by: vec4f, @location(5) bz: vec4f,
    @location(6) u: vec4f, @location(7) v: vec4f,
    @location(8) velocity: vec4f, @location(9) acceleration: vec4f,
    @location(10) wind: vec4f, @location(11) curve: vec4f,
    @location(12) motion: vec4f, @location(13) start: vec4f,
    @location(14) finish: vec4f, @location(15) seed: vec4f,
}
struct FieldVertex {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
    @location(1) @interpolate(flat) color: vec4f,
    @location(2) @interpolate(flat) emission: vec2f,
}
fn dice(input:u32)->f32 {
    var x = input * 747796405u + 2891336453u;
    x = ((x >> ((x >> 28u) + 4u)) ^ x) * 277803737u;
    return f32((x >> 22u) ^ x) / 4294967296.;
}
fn swatch(s:f32)->vec3f {
    let c=u32(s);
    return vec3f(vec3u(c>>16u,(c>>8u)&255u,c&255u))/255.;
}
@vertex fn vertex(@builtin(vertex_index) i:u32, f:Field) -> FieldVertex {
    let id=i/6u;
    let salt=id*7u+u32(f.seed.x)+(u32(f.seed.y)<<16u);
    let flags=u32(f.v.w);
    let sample_at=select(0u,id,(flags & 32u)!=0u);
    let cloud=field_points[sample_at];
    let v=vec4f(cloud.start.xyz+f.u.xyz*dice(salt)+f.v.xyz*dice(salt+1u),1.);
    let p=vec3f(dot(v,f.ax),dot(v,f.ay),dot(v,f.az));
    let goal=vec4f(cloud.finish.xyz,1.);
    let dest=vec3f(dot(goal,f.bx),dot(goal,f.by),dot(goal,f.bz));
    let delay=f.motion.w+f.motion.z*dice(salt+2u);
    let phase=select(f.velocity.w,fract(f.velocity.w+dice(salt+5u)),f.seed.z>0.);
    let t=saturate((phase-delay)/(1.-delay));
    var u=t;
    switch flags & 3u {
        case 1u:{ u=smoothstep(0.,1.,t); }
        case 2u:{ u=t*t; }
        case 3u:{ u=t*(2.-t); }
        default:{}
    }
    let seconds=u*(1.-delay)*f.acceleration.w;
    let angle=6.2831853*dice(salt+3u);
    let z=dice(salt+4u)*2.-1.;
    let dir=vec3f(vec2f(cos(angle),sin(angle))*sqrt(max(0.,1.-z*z)),z);
    let toward=dest-p;
    let force=f.acceleration.xyz+f.wind.w*select(-dir,toward/max(.0001,length(toward)),length(toward)>.0001);
    let gust=sin(dir.zxy*6.28+seconds*vec3f(5.3,7.4,6.7))*f.motion.x;
    let delta=seconds*(f.velocity.xyz+dir*f.motion.y+f.wind.xyz+gust+.5*force*seconds);
    let theta=f.curve.w*u;
    let cs=cos(theta);
    let sn=sin(theta);
    let r=p+delta-dest;
    let spin=vec3f(cs*r.x-sn*r.y,sn*r.x+cs*r.y,r.z);
    let world=dest+spin*select(1.,1.-u,(flags & 16u)!=0u)+4.*u*(1.-u)*f.curve.xyz;
    let clip=u_cam.view_proj*vec4f(world,1.);
    let depth=select(compute_ortho_depth(world),f.u.w,f.u.w>=0.);
    let size=mix(f.start.z,f.finish.z,u);
    let corner=array<vec2f,6>(vec2f(-1.,-1.),vec2f(1.,-1.),vec2f(-1.,1.),
                              vec2f(-1.,1.),vec2f(1.,-1.),vec2f(1.,1.))[i%6u];
    let uv=corner*(1.+min(4.,f.start.w*2.));
    var out:FieldVertex;
    let offset=uv*size/u_cam.viewport_time.xy;
    out.position=vec4f(clip.xy+clip.w*offset,depth*clip.w,clip.w);
    if clip.z<0. || clip.z>clip.w {out.position=vec4f(0.,0.,-1.,1.);}
    out.uv=uv;
    out.color=vec4f(mix(swatch(f.start.x),swatch(f.finish.x),u),mix(f.start.y,f.finish.y,u));
    out.emission=vec2f(f.start.w,f32((flags>>2u)&3u));
    return out;
}
@fragment fn fragment(input:FieldVertex)->@location(0) vec4f {
    let uv=abs(input.uv);
    let d=select(length(uv),max(uv.x,uv.y),input.emission.y==1.);
    let rolloff=select(saturate(.5+(1.-d)/max(.001,fwidth(d))),pow(saturate(1.-d),2.),input.emission.y==2.);
    let halo=input.emission.x*exp(-1.2*d*d);
    return vec4f(input.color.rgb*(1.+halo),input.color.a*saturate(rolloff+halo));
}
