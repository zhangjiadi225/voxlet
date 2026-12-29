import { runner } from './runner';
import { cycle, duration, prep, probeSteps, ramp, type Clip } from '../timing';

export const travel=516;
export const ground=runner.origin[1];
export const tau=2*Math.PI;
export const rad=Math.PI/180;
export const mix=(a:number,b:number,t:number)=>a+(b-a)*t;
export const ease=(t:number,a=0,b=1)=>{
  const v=Math.min(1,Math.max(0,(t-a)/(b-a)));
  return v*v*(3-2*v);
};

// Cubic Hermite samples. Slopes at heel strike and toe-off are the same
// speed as the moving road. Values are in original drawing coordinates.
type Sample=[phase:number,value:number,slope:number];
function curve(t:number,keys:Sample[]){
  let i=1;
  while(i<keys.length-1&&keys[i][0]<t)i++;
  const [a,x,s]=keys[i-1],[b,y,u]=keys[i];
  const v=Math.max(0,Math.min(1,(t-a)/(b-a)));
  return mix(x,y,ease(v))+(b-a)*v*(1-v)*(s*(1-v)-u*v);
}

// One full cycle is two contacts. The second foot is half a cycle ahead.
// Roll the boot over its toe before leaving the floor, then unfold the
// knee and come back under the pelvis at the speed of the planted sole.
const contact=.31;
const swingX:Sample[]=[[contact,-.15*travel,-travel],[.436,-190,0],[.565,-136,490],
  [.72,-23,1040],[.81,75,1040],[.907,133,0],[1,.16*travel,-travel]];
const clearance:Sample[]=[[contact,0,0],[.403,84,905],[.498,123,0],[.57,114,-180],[.72,98,-130],
  [.82,77,-180],[.91,48,-360],[1,0,0]];
const roll:Sample[]=[[0,30,0],[.16,30,0],[contact,65,290],[.451,149,0],[.585,126,-345],[.69,72,-585],
  [.81,24,-365],[.91,1,0],[1,30,0]];
const suspension:Sample[]=[[0,526,281],[.132,547,0],[.25,530,-262],[.403,499,0],[.5,526,281]];
const sole=[[-7,46],[1,57],[16,53],[73,21],[89,7],[92,-2]];

// While the toe is planted the ankle travels around the active contact
// point. Shift the support from the sole to the toe along the painted edge.
function pivotShift(turn:number){
  let shift=0;
  for(let i=2;i<sole.length;i++){
    const [x,y]=sole[i], next=sole[i+1];
    const until=next?Math.atan2(y-next[1],next[0]-x)/rad:90;
    const prev=sole[i-1];
    const from=Math.max(30,Math.atan2(prev[1]-y,x-prev[0])/rad);
    if(turn<=from)break;
    const project=(angle:number)=>x*Math.cos(angle*rad)-y*Math.sin(angle*rad);
    shift+=project(from)-project(Math.min(turn,until));
  }
  return shift;
}

export const probeTravel=172;
const advance=(ms:number,near:boolean)=>{
  const [lift,plant]=probeSteps[near?0:1];
  return ease(ms,lift,plant);
};
// Match the final ground speed of the shortened start to the run loop.
const launch:Sample[]=[[0,.5,0],[1,1,ramp/cycle]];

export function rhythm(clip:Clip,ms:number){
  if(clip==='land'||clip==='probe'){
    const u=ms/duration[clip];
    const step=clip==='probe'?(advance(ms,true)+advance(ms,false))/2:0;
    const anticipate=clip==='land'?ease(ms,175,310)*(1-ease(ms,310,500)):0;
    const weight=Math.sin(tau*step);
    const settle=clip==='land'?ease(ms,310,375)*(1-ease(ms,375,duration.land)):0;
    return {clip,ms,u,phase:step,distance:step*probeTravel,intensity:.115*weight**2,
      anticipate,settle,breath:clip==='land'?-settle*2:weight,
      rootX:1167-anticipate*9+weight*5,rootY:506+anticipate*39+settle*6-weight**2*8};
  }
  const starting=clip==='start',stopping=clip==='stop';
  const u=starting?Math.max(0,(ms-prep)/ramp):stopping?Math.min(1,ms/cycle):ms/duration[clip];
  const phase=starting?curve(u,launch):stopping?u-u*u/2:u;
  const distance=(starting?phase-.5:clip==='rest'?0:phase)*travel;
  const intensity=starting?ease(ms,45,620):stopping?1-ease(ms,52,743):clip==='run'||clip==='glance'?1:0;
  const anticipate=starting?ease(ms,0,prep)*(1-ease(u,0,.35)):0;
  const settle=stopping?ease(ms,340,580)*(1-ease(ms,580,duration.stop)):0;
  const bob=curve(phase%.5,suspension);
  const breath=clip==='rest'?Math.sin(tau*u):0;
  const rootY=mix(506,bob,intensity)+anticipate*23+settle*17-breath*1.75;
  const rootX=1167-anticipate*8+settle*10;
  return {clip,ms,u,phase,distance,intensity,anticipate,settle,breath,rootX,rootY};
}
export type Beat=ReturnType<typeof rhythm>;

function foot(b:Beat,near:boolean){
  const t=(b.phase+(near?0:.5))%1;
  const rest=near?-62:58;
  let x=t<contact?(.16-t)*travel:curve(t,swingX);
  let lift=t<=contact?0:curve(t,clearance);
  let turn=curve(t,roll);
  if(b.clip==='probe'){
    const foot=advance(b.ms,near);
    const arc=Math.sin(foot*Math.PI);
    return {x:rest+probeTravel*foot-b.distance,lift:47*arc,turn:30+12*arc};
  }
  if(b.clip==='rest'||b.clip==='land')return {x:rest,lift:0,turn:30};
  if(b.clip==='start'){
    if(near){
      const blend=ease(b.u,0,.88);
      x=mix(rest-b.distance,x,blend);
      lift*=ease(b.u,0,.43);
      turn=mix(30,turn,ease(b.u,0,.32));
    }else{
      // The supporting boot stays on its original patch of stone.
      x=mix(rest-b.distance,x,ease(t,.29,.47));
    }
  }
  if(b.clip==='stop'){
    const park=near?ease(t,.31,.495):ease(b.u,.04,.66);
    x=mix(x,rest+travel/2-b.distance,park);
    lift*=1-park;
    turn=mix(turn,30,park);
  }
  // Release the contact constraint smoothly after toe-off.
  x+=pivotShift(turn)*(1-ease(t,contact,.421));
  return {x,lift,turn};
}

// Solve hip → knee → ankle in the plane of travel. Both links retain
// their bind length. The sole is measured from the actual painted shoe.
export function leg(b:Beat,near:boolean) {
  const hipX=b.rootX+(near?-13:13), hipY=b.rootY;
  const {x,lift,turn}=foot(b,near);
  const s=Math.sin(turn*rad),c=Math.cos(turn*rad);
  const heel=Math.max(...sole.map(([u,v])=>s*u+c*v));
  const dx=runner.origin[0]+x-hipX;
  const dy=ground-heel-lift-hipY;
  const upper=Math.hypot(90,73),lower=Math.hypot(59,126);
  const reach=Math.min(Math.hypot(dx,dy),upper+lower);
  const cosine=(upper*upper+lower*lower-reach*reach)/(2*upper*lower);
  const fold=Math.PI-Math.acos(Math.max(-1,Math.min(1,cosine)));
  const thigh=Math.atan2(dx,dy)+Math.atan2(lower*Math.sin(fold),upper+lower*Math.cos(fold));
  return {hipX,hipY,thigh:(Math.atan2(90,73)-thigh)/rad,
    shin:(Math.atan2(59,126)-thigh+fold)/rad,boot:turn};
}
