import { rgb, trs } from '../surface.mjs';

const sub = (a,b) => [a[0]-b[0],a[1]-b[1],a[2]-b[2]];
const len = p => Math.hypot(...p);
const round = value => Math.round(value*10000)/10000;
const diff = (a,b) => sub(a,b).map(round);
const clamp = v => Math.max(0,Math.min(1,v));
export const mix = (a,b,t) => a+(b-a)*t;
export const hue = (a,b,t) => rgb(a).map((v,i)=>Math.round(mix(v,rgb(b)[i],clamp(t))));
export const signs = [-1,1];
const unitCross = ([a,b,c],[x,y,z]) => {
  const n = [b*z-c*y,c*x-a*z,a*y-b*x];
  const m = len(n);
  return m > 1e-8 ? n.map(v=>v/m) : [0,0,1];
};

// Each pair of sculpted cages has corresponding vertices. Sample both at
// identical patch coordinates so growth preserves the identity of every point.
export const growth = [[0,0],[.24,0],[.31,.09],[.45,.62],[.6,.98],[.69,1],[1,1]];

export function sculpt(scene, name, parent, offset, creature=parent.creature) {
  const node = scene.joint(creature+(name?'_'+name:''),parent.key,offset);
  node.creature=creature;
  let serial=0, deltas;
  function put(point,normal,r,color,adult,adultNormal,adultRadius) {
    if (adult) {
      if (!deltas) {
        deltas = [];
        const target = node.key + '_adult';
        const solid = scene.source.representations.solid;
        solid.morph_targets ??= {};
        solid.morph_targets[target] = {part:node.key,base_geometry_revision:creature+'-v1',deltas};
        scene.source.drivers[target] = {
          rep:'solid',scope:'actor_pose',input:{kind:'param',param:creature},
          target:{kind:'morph_weight',part:node.key,target},
          samples: growth.map(([input,value])=>
            ({input,value:{kind:'scalar',value}})),
        };
      }
      deltas.push({address:{kind:'named',patch:'skin',point_id:'v'+serial},
        pos_delta:diff(adult,point),normal_delta:diff(adultNormal,normal),radius_delta:round(adultRadius-r)});
    }
    node.dot(point,normal,r,color);
    ++serial;
  }
  node.put = put;
  node.evolve = frames => node.drive(creature,frames.map(([p,...args])=>[p,trs(...args)]));
  return node;
}

function spline(a,b,c,d,t) {
  return b.map((x,i) => x+.5*t*((c[i]-a[i])+t*(2*a[i]-5*x+4*c[i]-d[i]+t*(3*(x-c[i])+d[i]-a[i]))));
}
function ring(row,u) {
  const n=row.length, j=Math.floor(u)%n;
  return spline(row[(j+n-1)%n],row[j],row[(j+1)%n],row[(j+2)%n],u-Math.floor(u));
}
function slice(rows,v) {
  const j=Math.max(0,Math.min(rows.length-2,Math.floor(v)));
  const b=rows[j], c=rows[j+1], a=rows[j-1]??b, d=rows[j+2]??c;
  return b.map((pt,i)=>spline(a[i],pt,c[i],d[i],v-j));
}
function edge(a,b) {
  return len(sub(a,b));
}
function walk(rows,i) {
  return Math.max(...rows[i].map((a,j)=>edge(a,rows[i+1][j])));
}
function rowAt(rows,v) {
  const mid=slice(rows,v), top=slice(rows,v+.008), bottom=slice(rows,v-.008);
  return {
    mid,
    sample(u) {
      const at=ring(mid,u);
      const tangent=sub(ring(mid,u+.008),ring(mid,u-.008));
      const up=sub(ring(top,u),ring(bottom,u));
      return [at,unitCross(tangent,up)];
    }
  };
}

// A closed quad strip through manually paired sections. Adaptive tessellation
// is driven by the larger pose to preserve the red ribbons through the reveal.
export function mesh(node, child, adult, gap, pigment) {
  const n=child[0].length;
  for(let i=0;i<child.length-1;i++) {
    const a=walk(child,i), b=adult?walk(adult,i):a;
    const steps=Math.max(1,Math.ceil(Math.max(a,b)*1.1/gap));
    for(let j=0;j<steps;j++){
      const v=i+(j+.5)/steps;
      const c=rowAt(child,v), d=adult?rowAt(adult,v):null;
      for(let k=0;k<n;k++) {
        const l=(k+1)%n;
        const ca=edge(c.mid[k],c.mid[l]), da=d?edge(d.mid[k],d.mid[l]):ca;
        const across=Math.max(1,Math.ceil(Math.max(ca,da)*1.1/gap));
        const r=Math.max(.0025,Math.max(a/steps,ca/across)*1.079);
        const bigR=Math.max(.0025,Math.max(b/steps,da/across)*1.079);
        for(let f=0;f<across;f++) {
          const u=k+(f+(j%2?.67:.33))/across;
          const [p,normal]=c.sample(u);
          const color=typeof pigment==='function'?pigment(p,v/(child.length-1),u/n,normal):pigment;
          if (d) {
            const [ap,an]=d.sample(u);
            node.put(p,normal,r,color,ap,an,bigR);
          } else node.put(p,normal,r,color);
        }
      }
    }
  }
}

// Front seam, cheek ridges, widest point, temporal line, occipital seam.
export function bilateral(rows) {
  return rows.map(([z,front,...coords])=>{
    const right=[];
    for(let i=0;i<coords.length;i+=2) right.push([coords[i],coords[i+1],z]);
    return [[0,front,z],...right,...right.slice(0,-1).reverse().map(([x,y])=>[-x,y,z])];
  });
}

const profile = [[0,-1],[.67,-.79],[1,-.14],[.83,.59],[.31,.94],[-.31,.94],[-.83,.59],[-1,-.14],[-.67,-.79]];
// Blade sections for tufts and cloisonné decoration. A section carries
// a centre, half span and depth; the whole piece twists with its centreline.
export function strand(path,axis) {
  return path.map(([x,y,z,w,h=w],i)=>{
    const t=sub(path[Math.min(i+1,path.length-1)],path[Math.max(i-1,0)]);
    const across=unitCross(axis,t);
    const up=unitCross(t,across);
    return profile.map(([u,v])=>[x,y,z].map((b,k)=>b+across[k]*w*u+up[k]*h*v));
  });
}
export function lock(node,path,color,gap=.051,adult=null,axis=[0,1,0]) {
  mesh(node,strand(path,axis),adult&&strand(adult,axis),gap,color);
}
export function columns(path) {
  return path.map(([x,y,z,w,d])=>profile.map(([u,v])=>[x+w*u,y+d*v,z]));
}
export function measured(node,path,adult,gap,color) {
  mesh(node,columns(path),adult&&columns(adult),gap,color);
}

// Two opposed translations add up to the jump while the cub is idle,
// then cancel once it starts to evolve. The second joint always undoes
// the first rotation, preserving the world orientation of every child.
export function juvenileJump(scene,parent,keys) {
  const rise=sculpt(scene,'rise',parent);
  const pivot=sculpt(scene,'pivot',rise);
  const fall=sculpt(scene,'fall',pivot);
  const pose=sculpt(scene,'pose',fall);
  for(const node of [rise,pivot,fall,pose])node.dot([0,0,0],[0,0,1],.002,'468077');
  const height=q=>{
    const i=keys.findIndex(([t])=>t>=q);
    if(i<1)return 0;
    const [a,low]=keys[i-1], [b,high]=keys[i];
    return mix(low,high,(q-a)/(b-a));
  };
  rise.animate(160,q=>trs([0,0,height(q)*.5]));
  fall.animate(160,q=>trs([0,0,-height(q)*.5]));
  const rotation=sign=>[[0,180],[.018,180],[.081,90],[.137,0],[1,0]].map(([t,angle])=>
    [t,undefined,1,sign*angle,[0,1,0]]);
  pivot.evolve(rotation(1));
  pose.evolve(rotation(-1));
  return pose;
}
