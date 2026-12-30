// Small modelling tools for the two orbitable exhibits. Authored contours
// are sampled directly into editable, joint-local Voxlet surface patches.
export const tau = 2 * Math.PI;
const round = n => Math.round(n * 10000) / 10000;
const xyz = p => p.map(round);
const add = (a,b) => a.map((v,i) => v+b[i]);
const diff = (a,b) => a.map((v,i) => v-b[i]);
const cross = ([a,b,c],[x,y,z]) => [b*z-c*y,c*x-a*z,a*y-b*x];
const unit = p => { const n = Math.hypot(...p) || 1; return p.map(v => v/n); };
export const rgb = color => typeof color === 'string' ? color.match(/../g).map(c => parseInt(c,16)) : color;
export const tint = (c,s) => rgb(c).map(v => Math.max(0,Math.min(255, Math.round(v*s))));
const white = [255,255,255];

export function trs(translation = [0,0,0], scale = 1, angle = 0, axis = [0,0,1]) {
  const q = angle * Math.PI / 360;
  return { translation: xyz(translation), scale: xyz(typeof scale === 'number' ? [scale,scale,scale] : scale),
    rotation_quat: [...axis.map(v => v * Math.sin(q)), Math.cos(q)] };
}

export function sculpture(id, name, camera, duration = 8000) {
  const nodes = {}, parts = {}, params = {}, drivers = {}, tracks = {};
  const solid = { kind: 'surface', spacing: .085, double_sided: true, nodes };
  const loop = { beats_ms: [0,duration], looped: true, angles_deg: {}, representation_tracks: { solid: tracks } };
  const source = { schema_version: 5, entity_id: id, display_name: name, license: 'MIT', parts,
    actions: { idle: loop }, representations: { solid }, params, drivers };
  const cast = { id, assets: { base: { directory: 'base', rep: 'solid' } },
    actors: { subject: { asset: 'base', action: 'idle' } }, cameras: [{ id: 'study', name, ...camera }] };
  function joint(key, parent, offset = [0,0,0]) {
    if (key in parts || (parent && !parts[parent])) throw Error('Invalid joint: ' + key);
    parts[key] = { role: key, parent };
    const patches = {};
    nodes[key] = { offset: xyz(offset), axis: [0,0,1], patches };
    let serial = 0;
    function primitive(shape, center, color, spacing, emissive, rotation_deg) {
      patches['p' + serial++] = { center: xyz(center), shape, spacing, rotation_deg, material:
        { rgb: rgb(color), roughness: .63, emissive } };
    }
    let num = 0;
    function dot(pos, normal, radius, color) {
      const point = { pos: xyz(pos), normal: xyz(normal), radius: round(radius), material: { rgb: rgb(color) } };
      const patch = patches.skin ??= { center: [0,0,0], material: { rgb: white }, shape: { kind: 'points', points: {} } };
      patch.shape.points['v'+ num++] = point;
    }
    return {
      key, dot,
      box(center, size, color, spacing, light = 0, angle = 0) {
        primitive({ kind: 'box', size: xyz(size) }, center, color, spacing, light, [0,0,angle]);
      },
      lathe(center, profile, color, spacing, light = 0, rotation) {
        primitive({ kind: 'revolve', profile: profile.map(xyz) }, center, color, spacing, light, rotation);
      },
      animate(samples, pose) {
        tracks[key] = { kind: 'trs', keys: Array.from({length: samples+1}, (_,i) => ({
          ms: Math.round(duration*i/samples), ...pose(i/samples),
        })) };
      },
      drive(param, frames) {
        params[param] = { kind: 'scalar', min: 0, max: 1, default_value: 0, allow_host: true };
        drivers[key] = { rep: 'solid', scope: 'actor_pose', input: { kind: 'param', param },
          target: { kind: 'bone_trs', part: key },
          samples: frames.map(([input, value]) => ({input,value:{kind:'trs', ...value}})) };
      },
    };
  }
  return { source, cast, joint };
}

// Catmull-Rom interpolant through the drawing's section lines.
function section(path, u) {
  const step = Math.min(path.length-2,Math.floor(u));
  const b = path[step], c = path[step+1], a = path[step-1] ?? b, d = path[step+2] ?? c;
  const f = u - step;
  return b.map((v,i) => v + .5*f*(c[i]-a[i]+f*(2*a[i]-5*v+4*c[i]-d[i]+f*(3*(v-c[i])+d[i]-a[i]))));
}

function sample(joint, path, color, spacing, frame) {
  const n = path.length-1;
  for (let i=0; i<n; i++) {
    const rows = Math.max(2,Math.ceil(Math.hypot(...diff(path[i],path[i+1]))*1.18/spacing));
    for (let j=0; j<rows; j++) {
      const u = i + (j+.5)/rows;
      const p = section(path,u), back = section(path,u-.012), next = section(path,u+.012);
      const [centre, x, y, width, depth] = frame(p,diff(next,back));
      const before = frame(back,diff(next,back)), after = frame(next,diff(next,back));
      const steps = Math.max(4,Math.ceil(tau*Math.max(width,depth)/spacing));
      for (let k=0; k<steps; k++) {
        const a = (k + .5*(j%2))*tau/steps, c=Math.cos(a), s=Math.sin(a);
        const pt = ([o,r,t,w,h]) => o.map((v,l) => v+r[l]*w*c+t[l]*h*s);
        const pos = pt([centre,x,y,width,depth]);
        const tangent = x.map((v,l) => -v*width*s + y[l]*depth*c);
        const normal = unit(cross(tangent, diff(pt(after),pt(before))));
        const shade = typeof color === 'function' ? color(pos,u/n,c,s) : color;
        joint.dot(pos, normal, spacing*.87,shade);
      }
    }
  }
}

// Section order is height, half-width, half-depth, centre Y, centre X.
export function loft(joint, rows, color, spacing = .065) {
  sample(joint, rows.map(([z,w,d,y=0,x=0]) => [z,w,d,y,x]), color,spacing,
    ([z,w,d,y,x]) => [[x,y,z],[1,0,0],[0,1,0],Math.max(.002,w),Math.max(.002,d)]);
}

// Tufts, horns, tails and leaf vanes follow their own centreline.
export function sweep(joint, path, color, spacing=.067, axis=[0,1,0]) {
  sample(joint,path.map(([x,y,z,w,d=w])=>[x,y,z,w,d]),color,spacing,
    ([x,y,z,w,d],delta) => {
      const normal = unit(delta.slice(0,3));
      const right = unit(cross(axis,normal));
      return [[x,y,z],right,unit(cross(normal,right)),Math.max(.001,w),Math.max(.001,d)];
    });
}

export function bead(joint, pos, r, color, light = 0) {
  joint.lathe(pos, [[.02,-1],[.69,-.74],[.97,-.28],[1,.15],[.8,.65],[.35,.95],[.02,1]]
    .map(pair=>pair.map(v=>v*r)), color, r*.46, light);
}
