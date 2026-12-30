import { onBank } from '../../../../src/registries/featured/qingqiu.ts';
import { tint } from '../surface.mjs';

const diff = (a, b) => a.map((v, i) => v - b[i]);

// The illustration is a registration drawing. Outline coordinates are its
// original pixels, depth is measured in scene units along the receding axis.
// Front-to-back part order tells us which coat to continue under a joint.
export function carving(scene, { width, height, data, cutout, stride: sample = 0 }) {
  if (width !== 1774 || height !== 887) throw Error('Qingqiu drawing registration changed');
  const occupied = new Uint8Array(width * height);
  const front = new Float32Array(width * height).fill(-100);
  const background = cutout ?? sky(width,height,data);
  const nodes = new Map();
  function pivot(name, parent, origin) {
    const p = onBank(...origin);
    const bone = scene.joint(name, parent, parent ? diff(p, nodes.get(parent).p) : p);
    nodes.set(name, { p, bone });
    return bone;
  }
  function bone(name,parent,origin) {
    const pen=pivot(name,parent,origin);
    pen.dot([0,0,0], [0,-1,0], .002, '713126');
    return pen;
  }
  // Camera-space registration enables a stepped relief on curved surfaces
  // without distorting the expressions on the chosen oblique view.
  function coat(name, contour, guide, radius, { step = 2, fire = false, eye } = {}) {
    step=Math.max(step,sample);
    const { p:node, bone:pen } = nodes.get(name);
    const { left, top, stride, mask } = raster(contour);
    const source = new Int32Array(mask.length).fill(-1);
    const ink = new Uint8Array(mask.length);
    const index = k => left + k % stride + (top + Math.floor(k / stride)) * width;

    for (let k=0; k<mask.length; k++) {
      if (!mask[k]) continue;
      const i = index(k);
      if (occupied[i]) continue;
      // The blue negative spaces between tufts and tails remain real gaps.
      if (fire ? Math.max(data[i*4],data[i*4+1])<125 : background[i]) {
        mask[k]=0;
      } else {
        ink[k]=1;
        source[k]=i;
      }
    }
    if(!fire) clean(mask,ink,stride);
    const hidden = distances(ink, stride, 1, source);
    // Reflect the next lock into the hidden patch instead of stretching a
    // single line of pixels when neighbouring tails change their spacing.
    for (let k=0; k<mask.length; k++) {
      if (!mask[k] || ink[k] || source[k]<0) continue;
      const p = source[k], i = index(k);
      const dx = p%width-i%width, dv = Math.floor(p/width)-Math.floor(i/width);
      if (hidden[k]>44 || !mask[k+Math.round(dx*.5)+Math.round(dv*.5)*stride] ||
          !mask[k+Math.round(dx*.8)+Math.round(dv*.8)*stride]) {
        mask[k]=0;
        continue;
      }
      const reflected=k+2*(dx+dv*stride);
      if(ink[reflected]) source[k]=source[reflected];
    }
    const inside = distances(mask, stride, 0);
    const near = new Float32Array(mask.length), far = new Float32Array(mask.length);
    for (let k=0; k<mask.length; k++) {
      if (!mask[k] || source[k]<0) continue;
      const i=index(k);
      const axis = spine(guide, i%width, Math.floor(i/width));
      const depth = radius * (1 - Math.exp(-inside[k]/(radius * 7)));
      const light = data[source[k]*4+1]/255;
      const shell = axis - depth - light*.24;
      // Keep the hand-carved terraces. Extend the recently occluded surface
      // behind its neighbour, with enough overlap for the return stroke.
      near[k]=Math.max(front[i]+.52, Math.round(shell*4)*.25);
      far[k]=Math.max(near[k]+.18, axis+depth*.94);
      if (!occupied[i]) {
        occupied[i]=1;
        front[i]=near[k];
      }
    }
    const put = (k, y, shade, size, normal, detail=false) => {
      const i=index(k), src=source[k]*4;
      const u=i%width, v=Math.floor(i/width);
      const local=diff(onBank(u,v,y),node);
      const color=tint([data[src],data[src+1],data[src+2]],shade);
      if (eye?.(u,v,local,color,size,detail)) return;
      pen.dot(local,normal,size,color);
    };
    const gap = step*.1;
    for (let v=1; v<mask.length/stride-1; v+=step) {
      for (let u=1; u<stride-1; u+=step) {
        const k=u+stride*v;
        if (!mask[k] || source[k]<0) continue;
        const pigment = ink[k] ? 1 : .84 - .19*Math.min(1,hidden[k]/25);
        put(k,near[k],pigment,gap*.96,[0,-1,0],true);
        if ((u-1)%(2*step)===0 && (v-1)%(2*step)===0) {
          put(k,far[k],.62,gap*1.96,[0,1,0]);
        }
        // Close the exposed risers of the stepped surface so parallax stays
        // solid at oblique angles. Sample the sides in their own plane.
        for (const offset of [-step,step,-step*stride,step*stride]) {
          const j=k+offset;
          const end = mask[j] ? near[j] : far[k];
          if (end-near[k] < gap*1.35) continue;
          const normal = Math.abs(offset)===step ? [Math.sign(offset),0,0] : [0,0,-Math.sign(offset)];
          for(let y=near[k]+gap*.83; y<end; y+=gap) put(k,y,.86*pigment,gap*1.07,normal);
        }
      }
    }
  }
  // Continue a small patch of painted fur under a moving feature.
  function swatch(u,v,w,h) {
    return (x,y)=>{
      const i=4*(Math.round(u+w*x)+Math.round(v+h*y)*width);
      return [data[i],data[i+1],data[i+2]];
    };
  }
  return {bone, socket:pivot, coat, swatch};
}

// Interpolate the depth of a few measured landmarks on each anatomical axis.
function spine(guide,u,v) {
  if (typeof guide==='number') return guide;
  let total=0, y=0;
  for (const [x,z,depth] of guide) {
    const weight=1/((x-u)**2+(z-v)**2+480);
    total+=weight;
    y+=weight*depth;
  }
  return y/total;
}

function raster(contour) {
  const xs=contour.filter((_,i)=>i%2===0), ys=contour.filter((_,i)=>i%2===1);
  const left=Math.min(...xs)-3, top=Math.min(...ys)-3;
  const stride=Math.max(...xs)-left+4;
  const mask=new Uint8Array(stride*(Math.max(...ys)-top+4));
  for (let y=top; y<top+mask.length/stride; y++) {
    const crossings=[];
    for(let i=0,j=xs.length-1; i<xs.length; j=i++) {
      if ((ys[i]>y)!==(ys[j]>y)) crossings.push(Math.ceil(xs[i]+(y-ys[i])*(xs[j]-xs[i])/(ys[j]-ys[i])));
    }
    crossings.sort((a,b)=>a-b);
    for(let i=0;i<crossings.length;i+=2) {
      const row=(y-top)*stride-left;
      mask.fill(1,row+crossings[i],row+crossings[i+1]);
    }
  }
  return { left, top, stride, mask };
}

// A pair of chamfer sweeps gives both a distance to the edge and a source
// texel for the inferred fur beneath an ear, collar or neighbouring tail.
function distances(mask,stride,seed,source) {
  const d=Float32Array.from(mask,m=>m===seed?0:1e5);
  const update=(k,j,cost) => {
    if(d[j]+cost<d[k]) {
      d[k]=d[j]+cost;
      if (source) source[k]=source[j];
    }
  };
  for(const s of [1,-1]) {
    for(let k=s>0?stride:mask.length-stride-1; k>=stride && k<mask.length-stride; k+=s) {
      if(!d[k] || k%stride===0 || k%stride===stride-1) continue;
      update(k,k-s,1);
      update(k,k-s*stride,1);
      update(k,k-s*(stride+1),Math.SQRT2);
      update(k,k-s*(stride-1),Math.SQRT2);
    }
  }
  return d;
}

// Flood from the exterior. Dark pupils and the line under the muzzle must
// not be keyed away just because they share the sky's value range.
function sky(w,h,data) {
  const open = new Uint8Array(w*h);
  const queue = new Int32Array(w*h);
  let read=0, end=0;
  // The bank encloses three more dark pockets between the legs.
  for (const p of [0,w*682+772,w*658+957,w*637+1120]) {
    open[p]=1;
    queue[end++]=p;
  }
  while(read<end) {
    const k=queue[read++];
    for(const j of [k-1,k+1,k-w,k+w]) {
      if(j<0 || j>=open.length || open[j] || data[j*4]>43 || data[j*4+1]>100) continue;
      const x = j%w, y=Math.floor(j/w);
      if ((x>419 && x<=441 && y>=548 && y<584 && x<436+.32*(y-548))
       || (x>1040 && x<1102 && y>437 && y<502)) continue;
      open[j]=1;
      queue[end++]=j;
    }
  }
  return open;
}

// A contour may graze a separate lock several pixels away. Do not turn
// those flecks into little floating shells when the two parts move apart.
function clean(mask,ink,stride) {
  const seen=new Uint8Array(mask.length);
  const queue=new Int32Array(mask.length);
  for(let k=0;k<mask.length;k++) {
    if(!ink[k] || seen[k]) continue;
    let at=0, end=1;
    queue[0]=k;
    seen[k]=1;
    while(at<end) {
      const i=queue[at++];
      for(const j of [i-1,i+1,i-stride,i+stride]) {
        if (!ink[j] || seen[j]) continue;
        seen[j]=1;
        queue[end++]=j;
      }
    }
    if(end<105) for(let j=0;j<end;j++) mask[queue[j]]=ink[queue[j]]=0;
  }
}
