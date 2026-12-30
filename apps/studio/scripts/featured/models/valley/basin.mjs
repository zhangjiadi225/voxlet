import { tint } from '../surface.mjs';
import { clamp, crag, drift, lerp, noise, panel, smooth, unit } from './stone.mjs';

const { abs, cos, sin, exp, hypot, min, max } = Math;
const coast = [
  [-17,-.6],[-15.7,-1.8],[-15.2,-4.77],[-13.52,-4.96],[-12.79,-7.73],
  [-11.03,-7.59],[-9.9,-8.88],[-8.04,-8.7],[-7.42,-9.39],[-5.28,-8.55],
  [-4.17,-9.34],[-2.51,-9.09],[-1.85,-10.25],[.82,-10.44],[2.48,-9.06],
  [6.37,-9.27],[7.16,-8.61],[9.04,-9.18],[11.33,-8.52],[11.81,-7.36],
  [14.07,-6.68],[14.81,-4.51],[15.91,-4.27],[16,-2.71],[17.46,-1.36],
  [17.14,1.32],[18,2.4],[17.5,5.76],[15.79,6.8],[15.13,9.31],[13.26,9.46],
  [12.67,10.45],[9.82,10.65],[6.29,9.19],[4.1,8.24],[3.72,7.36],[.89,8.49],
  [-1.67,7.68],[-2.31,6.42],[-4.1,5.83],[-6.17,8.2],[-8.43,8.3],[-11.37,10.52],
  [-14.55,10.15],[-14.71,9.01],[-16.76,7.54],[-16.22,5.96],[-17.71,4.33],
  [-17.11,2.71],[-18.39,1.12],
];
function inside(x,y) {
  let hit=false;
  for(let j=0;j<coast.length;j++){
    const [u,v]=coast[j],[a,b]=coast[(j+1)%coast.length];
    if((v>y)!==(b>y) && x<(a-u)*(y-v)/(b-v)+u) hit=!hit;
  }
  return hit;
}

// Rows run from the audience towards the twin crags. The valley centre
// keeps a saddle for the final reveal instead of forming an unbroken ridge.
const rise = [
  [.1,.1,.5,.4,.04,.8,1.09,.82,-.1,.54,.32,.08,-.2],
  [.45,.84,.4,.18,.43,.73,1.08,.69,.1,.63,.58,.41,.07],
  [1.1,1.2,.88,.53,1.06,1.34,1.2,1,.67,1.21,.9,.85,.83],
  [2.4,2.84,2.42,1.49,2.1,1.92,1.5,1.87,1.26,1.7,1.47,1.54,1.34],
  [2.77,3.58,3.8,3.7,2.85,2.46,3.74,2.8,2.47,3.57,2.53,1.84,3],
  [3,4.3,5.85,5.74,3.87,4.04,4.51,3.71,4.15,3.91,3.9,3.35,3.84],
  [4.1,5.11,6.09,6.21,5.66,4.36,4.86,4.32,3.95,3.9,4.1,5.43,4.58],
  [4.35,5.88,6.64,6.9,6.11,4.28,4.32,4.25,4.58,4.44,4.95,5.93,5.58],
  [6.11,6.6,6.68,7.15,5.82,4.39,4.12,4.25,4.85,5.65,6.74,6.59,5.39],
];
const channel=[
  [-12,4.67,-.14,.93],[-9.1,4.85,-.14,.96],[-7.52,4.19,-.05,1.17],
  [-5.9,4.24,0,1.04],[-4.48,4.67,.07,.8],[-2.89,5.85,.15,.93],
  [-1.9,6.03,.22,1],[-1.21,6.44,.98,.72],[.51,7.05,1.44,.57],
  [1.55,7.08,1.52,.56],[2.38,7.68,3.28,.76],[2.93,7.83,3.9,.8],[3.99,8,3.9,1.79],
];
function river(x,y) {
  let level=3.9;
  let d=hypot((x-7.85)*.93,(y-5.39)*1.29)-3.13;
  if (y<3.99) {
    const j=max(1,channel.findIndex(([py])=>py>=y));
    const [a,b,c,w]=channel[j-1], [u,v,k,h]=channel[j];
    const t=clamp((y-a)/(u-a));
    d=min(d,abs(x-lerp(b,v,t))-lerp(w,h,t));
    level=lerp(c,k,t);
  }
  const pool=hypot((x-11.98)*.701,(y+3.53)*1.17)-1.12;
  if(pool<d) { d=pool;level=.987; }
  return [d+.086*drift(x*2,y*2),level];
}
function relief(x,y) {
  const u=clamp((x+18)/36)*12, v=clamp((y+9)/20)*8;
  const i=min(11,Math.floor(u)),j=min(7,Math.floor(v));
  const row=k=>lerp(rise[k][i],rise[k][i+1],smooth(u-i));
  const z=lerp(row(j),row(j+1),smooth(v-j));
  return z+.236*drift(x*.84,y*.96)+.034*drift(x*3.3,y*3.9);
}

function landscape(island) {
  return function sample(x,y) {
    const [shore,water]=river(x,y);
    let d=1e3, perch=0;
    for(const {id,at} of island) {
      if(id==='kun') continue;
      const dist=hypot(at[0]-x,at[1]-y);
      if(dist<d) {d=dist;perch=at[2];}
    }
    const raw=lerp(perch,relief(x,y),smooth((d-.98)/1.35));
    const terrace=raw+.019*sin(raw*26);
    const h=lerp(water,terrace,smooth((shore+.056)/1.13));
    return {h,d,shore,water};
  };
}
function floor(base,land) {
  const step=.145;
  let prior=new Map();
  for(let j=-74;j<=75;j++) {
    const row = new Map();
    for(let i=-128;i<=126;i++) {
      const x=i*step,y=j*step;
      if(!inside(x,y))continue;
      const {h,d,shore}=land(x,y);
      const a=land(x+step*.5,y).h-land(x-step*.5,y).h;
      const b=land(x,y+step*.5).h-land(x,y-step*.5).h;
      const span=hypot(a,b,step),slope=span/step;
      const n=drift(x*.53,y*.55),spot=drift(x*4,y*4);
      const ray=sin(y*.75+x*.52+.99*drift(x*.184,y*.39));
      const sun=.83+.135*ray+.118*n+.092*spot;
      const shadeTree=exp(-((x+12)**2+(y-2.65)**2)/20);
      const shadeRoof=exp(-((x+4.86)**2+(y-4.38)**2)/4.19);
      const shadeRock=exp(-((x-14)**2+(y-3.2)**2)/14);
      const shadeBridge=exp(-((x-5.16)**2/6+(y-.37*x+5.96)**2/.68));
      const grass=y>2 ? ['256663','347b65','59934f'] : ['347d5e','679c54','a7bd56'];
      const path=.74*cos(x*.93+y*1.15)+.24*spot;
      let c=grass[n<-.3?0:n>.4?2:1];
      if(slope>1.24)c=slope>1.65?'264652':'426555';
      else if(path>.68 && d<3.6)c='979c5c';
      if(shore<.16)c=shore<0?'51bec3':'a2ac83';
      if(shore<-.05) {
        const current=sin(11.96*y+3.7*x+1.7*n+.73*spot);
        c=current>.97?'63c2bf':shore<-.54?'137989':'1aa1a1';
        if (b>.12)c=current>.53?'b3f8df':'7adaca';
      }
      const shadow=(1-.79*exp(-d*d/1.72))*(1-.48*shadeTree-.53*shadeRoof-.4*shadeRock-.61*shadeBridge);
      const paint=tint(c,sun*shadow);
      base.dot([x,y,h],unit(-a,-b,step),min(step*1.48,span)*1.145,paint);
      // Keep the spray face closed against the bank on the two steepest falls.
      for(const p of [row.get(i-1),prior.get(i)]){
        if(!p)continue;
        const pieces=Math.ceil(abs(h-p[2])/(step*1.16));
        for(let w=1;w<pieces;w++) {
          const q=w/pieces;
          base.dot([lerp(x,p[0],q),lerp(y,p[1],q),lerp(h,p[2],q)],unit(-a,-b,step),step*1.09,paint);
        }
      }
      row.set(i,[x,y,h]);
    }
    prior=row;
  }
}

function scarp(base,land) {
  const rim=[];
  coast.forEach(([x,y],i)=>{
    const [xx,yy]=coast[(i+1)%coast.length];
    const count=Math.ceil(hypot(xx-x,yy-y)/.197);
    for(let k=0;k<count;k++) {
      const u=lerp(x,xx,k/count),v=lerp(y,yy,k/count);
      const {h,shore}=land(u,v);
      rim.push({x:u,y:v,z:h,water:shore<0});
    }
  });
  const line=(p,t)=>{
    const {x,y,z}=p;
    const wave=.135*drift(x*1.29,y*1.34)+.12*drift(x*2.66,y*2.11);
    const s=t>0? .998+(.017+wave*.16)*sin(t*3.9)-.295*t**3 : .995;
    return [x*s,y*s,lerp(z,-3.36+.91*drift(x*.91,y)+wave,t)];
  };
  const cuts=[0,.056,.25,.58,.84,1];
  for(let i=0;i<rim.length;i++) {
    const a=rim[i], b=rim[(i+1)%rim.length];
    for(let j=1;j<cuts.length;j++){
      const lo=cuts[j-1],hi=cuts[j];
      panel(base,line(b,lo),line(a,lo),line(b,hi),line(a,hi),j<3?.206:.298,(_,u,[x,y,z])=>{
        const level=lerp(lo,hi,u),ridge=cos(z*4+x*.41+y*.32+.46*drift(x,y));
        const color=level<.046?'2b654f':level<.12?'355e53':level<.29?'254351':level<.57?'203849':'162b3e';
        const value=.88+.37*drift(x,y)+.074*ridge+.23*noise(i);
        return tint(color,value);
      });
    }
    const [x,y,z]=line(a,1),[u,v,w]=line(b,1);
    panel(base,[x,y,z],[u,v,w],[x*.51,y*.51,-3.56],[u*.51,v*.51,-3.56],.39,'152435');
  }
  base.box([0,0,-3.26],[12,6,.31],'152435',.47);
}

function peaks(base) {
  const pillars=[
    [12.46,9.07,3.6,12.08,1.6,1.25,.29],[13.99,8.28,3.3,10.18,1.72,1.15,.18],
    [12.18,7.69,3.9,10.95,1.23,1.11,-.02],[11.45,7.41,3.65,9.18,.94,.81,-.22],
    [9.88,9.17,3.72,10.31,2.8,1.66,.01],[8.24,8.81,3.9,11.03,1.12,1.05,.07],
    [6.83,8.27,3.49,9.22,1.28,.83,.08],[6.13,7.58,3.28,7.27,.95,.78,-.22],
    [10.94,7.99,3.83,10.49,1.33,.7,.01],[7.81,7.51,3.9,7.74,.7,.57,-.04],
    [15.24,6.98,3.45,8.14,1.66,1.06,.22],[16.37,4.04,2.32,6.16,1.68,1.29,.18],
    [13.32,5.67,2.56,6.85,1.44,1.31,-.21],[11.72,5.11,3.28,5.44,1.02,1.08,-.06],
    [15.24,2.85,1.99,4.36,1.3,1.02,-.14],[11.91,3.38,2.02,3.98,.83,.82,0],
    [-16.14,5.11,2.05,6.73,1.16,1.65,-.32],[-15.62,7.73,2.94,7.64,1.5,1.61,.21],
    [-13.9,6.46,2.68,7.34,1.47,1.58,.27],[-6.41,5.43,2.24,5.41,1.06,1.89,.18],
    [-4.62,5.17,1.91,4.8,1.15,1.08,.16],[-3.47,4.74,1.55,4.36,1.3,1.54,.01],
    [-16.45,-.95,-1.19,2.35,1.87,1.46,.06],[-10.04,1.72,.6,4.16,1.25,1.09,.05],
    [-14.13,-4.03,-2.61,1.41,1.48,1.6,-.25],[-12.19,-6.21,-2.74,.71,1.09,1.39,.23],
    [-6.87,-8.17,-2.81,.22,1.05,1.23,-.12],[-3.17,-8.75,-2.55,.65,1.02,1.09,-.2],
    [1.13,-8.99,-2.4,.96,1.33,1.21,.05],[2.61,-8.57,-2.53,.49,.95,1.39,.08],
    [9.78,-8.25,-2.48,.55,.79,.91,.08],[13.29,-5.71,-1.68,.62,1.61,1.16,.15],
    [16.25,-2.3,-1.34,1.75,1.15,1.53,.34],[-11.91,9.59,1.32,7.63,1.49,1.31,-.41],
    [-9.31,9.08,.73,6.41,1.53,1.47,.19],[-.67,7.43,1.46,4.92,1.43,1.32,.27],
    [2.48,7.2,1.53,4.86,1.72,1.28,-.22],[6.93,8.64,.92,5.65,1.09,.96,.08],
  ];
  pillars.forEach(([x,y,b,z,w,d,s],i)=>crag(base,x,y,b,z,w,d,1.74*i,'367659',s));
}

export function basin(base,island) {
  const land=landscape(island);
  floor(base,land);
  scarp(base,land);
  peaks(base);
  return (x,y)=>inside(x,y) ? land(x,y) : undefined;
}
