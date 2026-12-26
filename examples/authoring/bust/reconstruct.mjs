// Reconstruct a sparse 3D character from the licensed calibration art.
// Reads the original atlases with FFmpeg. No image is baked into the playback bundle.
// Run with "node reconstruct.mjs [output.json]" next to this script (or from repo root).
import { execFileSync } from 'node:child_process';
import { readFileSync, writeFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

const here = (path) => fileURLToPath(new URL(path, import.meta.url));
const read = (name) => JSON.parse(readFileSync(here(name), 'utf8'));
const doc = read('entity.json');
const model = doc.representations.solid;
const nodes = model.nodes;
const grids = new Map();
const views = read('calibration.json').views.filter(v => v.role === 'fit' && v.allow_fit);
if (views.length !== 7 || views.some(v => Math.abs(v.yaw_deg) === 45)) throw Error('Unexpected fit set');

// Each projection supplies a silhouette interval per scanline. Only calibration views
// contribute to geometry. The two diagonals are held out even for color sampling.
const references = views.map(({ yaw_deg, reference }) => {
  const { path_hint, natural_size: [width, height], crop_rect: [left, top, w, h] } = reference;
  if (!['courier.png', 'courier-near.png'].includes(path_hint)) throw Error('Unknown atlas');
  if (!grids.has(path_hint)) {
    const data = execFileSync('ffmpeg', ['-v','error','-i',here(path_hint),'-frames:v','1',
      '-f','rawvideo','-pix_fmt','rgb24','-'], { maxBuffer: width * height * 4 });
    if (data.length !== width * height * 3) throw Error('Unexpected image dimensions');
    grids.set(path_hint, data);
  }
  const data = grids.get(path_hint);
  function pixel(x, y) {
    const base = 3 * ((Math.floor(y) + top) * width + left + Math.floor(x));
    return [data[base], data[base + 1], data[base + 2]];
  }
  const rows = new Map();
  for (let y = 0; y < h; ++y) {
    let a = w, b = 0;
    for (let x = 0; x < w; ++x) {
      if (Math.min(...pixel(x, y)) < 180) { a = Math.min(a, x); b = x; }
    }
    if (b - a > w * 0.03) rows.set(y, [a, b]);
  }
  const y0 = Math.min(...rows.keys()), y1 = Math.max(...rows.keys());
  const scale = (y1 - y0) / 14;
  const angle = yaw_deg * Math.PI / 180;
  return {
    yaw: yaw_deg, c: Math.cos(angle), s: Math.sin(angle),
    row(z) {
      const y = Math.round(y0 + scale * (9.7 - z));
      const bounds = rows.get(y);
      if (!bounds) return null;
      const [a, b] = bounds;
      return {
        low: (a - w/2) / scale, high: (b - w/2) / scale,
        color: u => pixel(Math.max(a, Math.min(b, w/2 + u * scale)), y),
      };
    },
  };
});

const round = v => Math.round(v * 1000) / 1000;
const step = 0.09;
model.spacing = step;
doc.display_name = 'Courier • seven-view surface study';
doc.license = 'Project-local generated reference study';

// Work in world units. The small template supplies the hierarchy and stable
// control names, never a second layer of visible geometry under the scan.
const points = {};
for (const [id, n] of Object.entries(nodes)) {
  if (id.startsWith('eye')) n.offset[2] = -1;
  if (id === 'jaw' || id === 'mouth.open') n.offset[2] = -3.7;
  points[id] = {};
}
nodes.nose_bridge.offset = [0,-3.82,-1.95];
nodes.head.anchors.nose_tip = [0,-4.42,-2.25];
nodes.head.anchors.chin = [0,-3.22,-4.65];
for (const [side, sign] of [['l',1],['r',-1]]) {
  nodes.head.anchors['eye_outer.'+side] = [sign*2.85,-2.02,-0.75];
  nodes.head.anchors['ear_root.'+side] = [sign*3.65,0.52,-2.08];
  const corner = nodes['eye_corner.'+side];
  corner.anchors.outer = [sign*0.65,1.98,0.22];
  corner.patches.lash.shape.points['outer_'+side].pos = corner.anchors.outer;
}
function add(part, id, xyz, normal, rgb) {
  const node = nodes[part];
  const local = xyz.map((v,k) => round(v - node.offset[k] -
    (part === 'head' || part === 'torso' ? 0 : nodes.head.offset[k])));
  points[part][id] = {pos:local, normal: normal.map(round), radius:round(step * 0.89),
    material:{rgb,roughness:0.85}};
}

// Clip the cross section against each silhouette. Walk the actual edges in
// equal length intervals so a flat cheek is sampled as densely as the nose.
function clip(polygon, distance) {
  const next = [];
  polygon.forEach((a,i) => {
    const b = polygon[(i+1)%polygon.length], da = distance(a), db = distance(b);
    if (da <= 0) next.push(a);
    if ((da <= 0) !== (db <= 0)) next.push(a.map((v,k) => v+(b[k]-v)*da/(da-db)));
  });
  return next;
}

function section(z) {
  // Average neighbouring silhouette extents, not pigments. A one-pixel
  // outline step in one drawing must not leave a gap between scanlines.
  const strips = references.flatMap(ref => {
    const center = ref.row(z);
    if (!center) return [];
    const rows = [-2,-1,0,1,2].map(k=>ref.row(z+k*step)).filter(Boolean);
    const mean = key => rows.reduce((sum,r)=>sum+r[key],0)/rows.length;
    return [{...ref,...center, low:mean('low'), high:mean('high')}];
  });
  let polygon = [[-20,-20],[20,-20],[20,20],[-20,20]];
  for (const {c,s,low,high} of strips) {
    for (const sign of [-1,1]) {
      polygon = clip(polygon, ([x,y]) => sign*(x*c-y*s-(sign>0?high:low)));
    }
  }
  // The profile drawings place the outer canthi behind the tip of the
  // nose. Cut both temple planes using this correspondence. The visual
  // hull alone also contains the far cheek, so it overestimates depth.
  const profile = strips.find(r=>r.yaw===90);
  if (profile && z>0 && z<5.7) {
    const extent = Math.min(1, z/2.7, (5.7-z)/1.45);
    const weight = Math.max(0, Math.min(1,(z-2.45)/0.32,(4.75-z)/0.5));
    const depth = -3.92*weight - profile.high*(1-weight);
    const slope = (-2.02-depth)/2.85;
    for (const sign of [-1,1]) {
      polygon = clip(polygon, ([x,y]) => depth + sign*x*slope - y - (1-extent)*3);
    }
  }
  return {polygon, strips};
}

for (let iz=0; iz*step<14; iz++) {
  const z = 9.68 - iz*step;
  const {polygon, strips} = section(z);
  const front = strips.find(r=>r.yaw===0);
  const profile = strips.find(r=>r.yaw===90);
  if (!front || !profile) continue;
  let serial = 0;
  polygon.forEach(([ax,ay],index) => {
    const [bx,by] = polygon[(index+1)%polygon.length];
    const len = Math.hypot(bx-ax,by-ay);
    if (len < 0.001) return;
    const nx=(by-ay)/len, ny=(ax-bx)/len;
    const count = Math.ceil(len/step);
    for (let i=0; i<count; i++) {
      const t = (i+0.5)/count;
      const x = ax+(bx-ax)*t, y = ay+(by-ay)*t;
      const side = x > 0 ? 'l' : 'r';
      const sideView = strips.find(r=>r.yaw===(x>0?-90:90)) ?? profile;
      const frontFacing = y < -(profile.low+profile.high)/2;
      // Keep each feature on a single chart. In particular the ears on
      // the frontal silhouette must not be sampled again on the temples.
      const edge = Math.min(x-front.low, front.high-x);
      const face = z>0.3 && z<4.55;
      const useFront = frontFacing && (face ? Math.abs(x)<2.96 && y < -1.78 :
        z>=4.55 ? y < -2.35 : edge>0.22);
      const ref = useFront ? front : sideView;
      let u = ref.c*x-ref.s*y;
      if (face && !useFront && y<0) u = Math.sign(u)*Math.min(1.7,Math.abs(u));
      const inset = Math.min(0.12,(ref.high-ref.low)/3);
      let rgb = ref.color(Math.max(ref.low+inset, Math.min(ref.high-inset,u)));
      // The frontal jaw outline is an external border. On an oblique
      // surface it would paint a second jaw between cheek and ear.
      if (useFront && z>0.55 && z<3.55 && Math.abs(x)>1.45 && (edge<0.44 ||
          (Math.abs(x)>2.48 && z<3.28)) && y < -1.68) {
        rgb = front.row(2.45).color(Math.sign(x)*1.1);
      }
      // Use the hair pigment just inside the temple instead of leaking
      // the forehead from the profile's hairline onto the outer bangs.
      if (z>4.15 && Math.abs(x)>2.9 && rgb[0]>rgb[2]) {
        rgb = sideView.color(-Math.sign(x)*0.55);
      }
      const [red,green,blue] = rgb;
      let part = z < -0.88 ? 'torso' : 'head';
      if (part === 'head' && frontFacing) {
        if (z > 4.8 && blue > red && green < 132) part = 'hair.front';
        else if (z > 0.45 && z < 1.25 && Math.abs(x) < 1.1 && red > blue+36 && green < 165)
          part = Math.abs(x) < 0.42 && z < 0.9 ? 'mouth.open' : 'jaw';
        else if (z > 2.72 && z < 4.19 && Math.abs(x)>0.65 && Math.abs(x)<2.98)
          part = (z > 3.73 ? 'eyelid.' : 'eye_corner.') + side;
        else if (Math.abs(x)<0.6 && z>1.75 && z<2.85) part = 'nose_bridge';
        else if (Math.abs(x)>2 && Math.abs(x)<3 && z>1.2 && z<2.7) part = 'cheek.'+side;
      }
      // Moving the lashes or lips reveals the recessed facial surface. Use
      // the neighbouring cheek pigment from the same front reference there,
      // otherwise a closed eye would expose the back of the hollow skull.
      const id = 's'+iz+'_'+serial++;
      const eye = part.startsWith('eyelid.') || part.startsWith('eye_corner.');
      if (eye || part === 'jaw' || part === 'mouth.open') {
        const skin = front.row(2.45).color(x>0?1.1:-1.1);
        add('head', 'skin'+id, [x-0.06*nx,y-0.12*ny,z], [nx,ny,0], skin);
      }
      add(part, id, [x,y,z], [nx,ny,0], rgb);
    }
  });
}
// Transfer named edit handles to distinct, nearest real samples.
for (const [part, samples] of Object.entries(points)) {
  const node = nodes[part];
  const patch = Object.values(node.patches)[0];
  // The sampled positions already use node coordinates. Convert the old handles to
  // that space for matching, then drop the template patch's extra translation.
  const center = patch.center ?? [0,0,0];
  delete patch.center;
  for (const [name,handle] of Object.entries(patch.shape.points)) {
    const d = p => Math.hypot(...p.pos.map((v,k) => v-handle.pos[k]-center[k]));
    const [id, sample] = Object.entries(samples).reduce((a,b) => d(a[1])<d(b[1])?a:b);
    patch.shape.points[name] = sample;
    delete samples[id];
  }
  if (Object.keys(samples).length)
    node.patches.shell = { material:{rgb:[55,65,99]}, shape:{kind:'points',points:samples} };
}
for (const target of Object.values(model.morph_targets)) {
  target.deltas = [];
  for (const [patch,p] of Object.entries(nodes[target.part].patches)) {
    for (const [point_id,{pos:[x,,z]}] of Object.entries(p.shape.points)) {
      target.deltas.push({address:{kind:'named',patch,point_id},pos_delta:target.part==='jaw'
        ? [round(x*0.08),-0.06,round(Math.abs(x)*0.28)]
        : [0,-0.22,round(-z-0.27)]});
    }
  }
}
// The centre of the lip follows the jaw line when smiling. The opening
// continues to use its own independent scalar.
doc.drivers.smile.samples.at(-1).value.translation = [0,-0.05,0.02];
// The angular spacing in a drawn turnaround need not be uniform. A
// separate pivot preserves the requested angle for the view driver; its
// child compensates only the drawing, never the shared simulation state.
doc.parts.turn = {role:'helper',parent:'torso',limits_deg:[-95,95]};
doc.parts.head.parent = 'turn';
nodes.turn = {offset:nodes.head.offset,axis:[0,0,1],patches:{}};
nodes.head.offset = [0,0,0];
doc.drivers.head_turn.target.part = 'turn';
doc.drivers.nose_angle.input.reference_bone = 'turn';
doc.drivers.face_angle = {
  rep:'solid', scope:'view_relative', input:doc.drivers.nose_angle.input,
  target:{kind:'bone_angle',part:'head',axis:[0,0,1]},
  samples:views.map(({yaw_deg:input})=>({
    input, value:{kind:'scalar',value: Math.sign(input)*({0:0,30:-15,60:-6,90:0}[Math.abs(input)])}
  }))
};
// Leave the calibration keys neutral. Test expressions in between them.
const tracks = doc.actions.turn_live.param_tracks;
tracks.blink = [0,485,540,595,1210,1270,1335,1800].map((ms,i)=>({ms,value:i===2||i===5?1:0}));
tracks.smile = [0,600,765,900,1040,1200,1800].map((ms,i)=>({ms,value:i===2||i===4?0.8:0}));
tracks.mouth_open[3].ms=895;
writeFileSync(process.argv[2] ?? here('courier.json'), JSON.stringify(doc) + '\n');
console.log('Fit angles', references.map(r => r.yaw), 'Surface points',
  Object.fromEntries(Object.entries(points).map(([k,v])=>[k,Object.keys(v).length])));
