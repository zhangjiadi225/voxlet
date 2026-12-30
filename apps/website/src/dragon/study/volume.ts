import type { VoxletAuthorRequest, VoxletEntitySource, VoxletSurfacePoint, VoxletSurfaceMaterial } from '@voxlet/web-full/runtime';
import type { Atlas, Vec } from '../atlas';

export type Outline = [id:string,parent:string|null,x:number,y:number,depth:number,radius:number,contour:string];
export type KeyPose = {
  name:string;
  unit:number;
  origin:[number,number];
  parts:Outline[];
  loose:[string,string][];
  // A moving joint can expose cloth that was behind another limb in the
  // illustration. Resample the unseen patch from the same source garment.
  paint?:(id:string, art:Atlas, x:number, y:number)=>number;
};

// Authoring uses the studio surfel path. Reverse its filmic response once at
// import, otherwise the brush-painted midtones receive a second highlight.
const channel=Array.from({length:256},(_,value)=>{
  const t=Math.pow(value/255,2.2);
  const a=2.51-2.43*t, b=.03-.59*t;
  const linear=(Math.sqrt(b*b+.56*a*t)-b)/(2*a);
  return Math.round(255*Math.pow(Math.max(0,Math.min(1,(linear-.0075)/2.68)),1/2.2));
});

// The sections come from the drawing's silhouette. Distance to the two
// boundaries controls the rounded core and the edge of each separate form.
function sections(outline:Outline,loose:string,art:Atlas,step:number,unit:number,paint:KeyPose['paint']) {
  const [id,,px,py,,radius,contour]=outline;
  const coords=(contour+' '+loose).match(/[0-9]+/g)!.map(Number);
  const xs=coords.filter((_,i)=>i%2===0), ys=coords.filter((_,i)=>i%2===1);
  const x0=Math.min(...xs)-5, y0=Math.min(...ys)-5;
  const grid=document.createElement('canvas');
  const w=grid.width=Math.ceil((Math.max(...xs)-x0+5)/step);
  const h=grid.height=Math.ceil((Math.max(...ys)-y0+5)/step);
  const context=grid.getContext('2d')!;
  context.scale(1/step,1/step);
  context.translate(-x0,-y0);
  context.fill(new Path2D(contour));
  if (loose) {
    context.lineWidth=6;
    context.lineCap='round';
    context.stroke(new Path2D(loose));
  }
  const coverage=context.getImageData(0,0,w,h).data;
  const distance=new Float32Array(w*h);
  const pixels=new Uint32Array(w*h);
  const X=(i:number)=>x0+((i%w)+.5)*step;
  const Y=(i:number)=>y0+(Math.floor(i/w)+.5)*step;
  const cloth=/body|sleeve|cuff|leg|trouser|arm/.test(id);
  for(let i=0;i<distance.length;i++) {
    if(coverage[i*4+3]<104) continue;
    const x=Math.floor(X(i)),y=Math.floor(Y(i));
    const rgb=pixels[i]=paint?paint(id,art,x,y):art.at(x,y);
    const r=rgb>>16, g=rgb>>8&255, b=rgb&255;
    const sky=b>r+(cloth?49:15)&&b>g+(id==='tail'?43:cloth?36:19)&&r<96;
    const halo=id.startsWith('horn')&&r<92&&g<61&&b>g+6;
    if(!sky&&!halo)distance[i]=10000;
  }
  const pass=(k:number)=>{
    for(let i=k>0?w+1:w*(h-1)-2;i>=w+1&&i<w*(h-1)-1;i+=k) {
      if(distance[i])distance[i]=Math.min(distance[i],distance[i-k]+1,distance[i-k*w]+1,
        distance[i-k*(w+1)]+1.414,distance[i-k*(w-1)]+1.414);
    }
  };
  pass(1);
  pass(-1);
  const field=new Float32Array(distance.length);
  for(let i=0;i<field.length;i++) {
    if(!distance[i]) continue;
    const t=Math.min(1,(distance[i]-.5)*step/radius);
    field[i]=radius*Math.sqrt(t*(2-t));
  }
  // Fair the medial creases of the distance field. Keep the contour fixed.
  const scratch=new Float32Array(field.length);
  for(let j=0;j<4;j++) {
    for(let i=w;i<field.length-w;i++)
      if(distance[i])scratch[i]=(field[i]*4+field[i-w]+field[i+w]+field[i+1]+field[i-1])/8;
    field.set(scratch);
  }
  const tone=new Map<number,VoxletSurfaceMaterial>();
  const front:Record<string,VoxletSurfacePoint>={}, back:Record<string,VoxletSurfacePoint>={};
  const fix=(n:number)=>Math.round(n*1000)/1000;
  const tint=(rgb:number)=>{
    let ink=tone.get(rgb);
    if(!ink) {
      // Keep the painted light in the albedo. Only a small proportion of
      // the colour responds to the renderer's studio light and rim.
      const c=(shift:number)=>channel[rgb>>shift&255];
      ink={rgb:[c(16),c(8),c(0)],emissive:1,roughness:1};
      tone.set(rgb,ink);
    }
    return ink;
  };
  const side=(i:number,sign:number,spacing:number)=>{
    const x=X(i), y=Y(i);
    const dx=(field[i+1]-field[i-1])/(2*step);
    const dz=(field[i-w]-field[i+w])/(2*step);
    const n=Math.hypot(dx,1,dz);
    const facing=Math.max(3.3,n*1.28);
    const f=Math.hypot(dx,facing,dz);
    const normal:Vec=[fix(-dx/f),fix(facing*sign/f),fix(-dz/f)];
    const pos:Vec=[fix((x-px)/unit),fix(sign*field[i]/unit),fix((py-y)/unit)];
    const rgb=pixels[i];
    const size=fix(step*spacing*Math.min(1.18,Math.sqrt(n))/unit);
    const vertex={pos,normal,material:tint(rgb),radius:size};
    if(sign===-1) front['d'+i]=vertex;
    else back['b'+i]=vertex;
  };
  for(let i=w;i<field.length-w;i++) {
    if(!distance[i])continue;
    side(i,-1,.84);
    if(distance[i]<2.5)side(i,1,.74);
    else if(i%w%3===0&&Math.floor(i/w)%3===0)side(i,1,Math.min(2.72,distance[i]*.66));
  }
  const patch=(points:Record<string,VoxletSurfacePoint>)=>({
    material:{rgb:[255,255,255] as Vec},shape:{kind:'points' as const,points},
  });
  return {paint:patch(front),reverse:patch(back)};
}

export function volume(art:Atlas,pose:KeyPose,representation='study'):VoxletEntitySource {
  const parts:VoxletEntitySource['parts']={};
  type Rep=Extract<VoxletEntitySource['representations'][string],{kind:'surface'}>;
  const nodes:Rep['nodes']={};
  const {unit,origin:[cx,cy]}=pose;
  const anchor=([,,x,y,d]:Outline):Vec=>[(x-cx)/unit,d/unit,(cy-y)/unit];
  for(const part of pose.parts) {
    const [name,parent]=part;
    const base=parent?anchor(pose.parts.find(([id])=>id===parent)!):[0,0,0];
    const offset=anchor(part).map((v,k)=>v-base[k]) as Vec;
    const loose=pose.loose.filter(([id])=>id===name).map(([,line])=>line).join(' ');
    const detail=/head|fringe|ear|horn|wick|handle|bow|hand/.test(name);
    const step=detail?1:Math.max(1,unit/13);
    const patches=sections(part,loose,art,step,unit,pose.paint);
    parts[name]={role:name,parent:parent??undefined};
    nodes[name]={offset,patches,binding:{kind:'rigid'},axis:[1,0,0]};
  }
  return {
    schema_version:5,entity_id:'courier_'+pose.name,parts,license:'MIT',
    representations:{[representation]:{kind:'surface',spacing:.105,double_sided:true,nodes}},
  };
}

export function poseScene(art: Atlas, pose: KeyPose): VoxletAuthorRequest {
  return {op:'scene',sources:{keeper:volume(art,pose)},
    cast:{id:'study_'+pose.name,assets:{keeper:{directory:'keeper',rep:'study'}},
      actors:{keeper:{asset:'keeper'}},cameras:[{id:'main',name:'Key pose',target:[0,0,29],yaw_rad:0,pitch_rad:0,ortho_height_voxels:70}]}};
}
