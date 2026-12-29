import defaults from './direction.json';
import { beats } from '../stage/greeting/timing';
import { clamp, ease, mix, type Point } from './curves';
import { duration, settleMs } from '../dragon/timing';
import type { Road } from '../journey';

export const direction=Object.freeze(defaults);
export const referenceScreen={width:1672,height:941,portrait:false};
export type { Point };
export type View={x:number;y:number;scale:number};
type Screen={width:number;height:number;portrait:boolean};
export type Frame=Screen & {
  ms:number;time:number;shot:number;position:number;view:View;reduced:boolean;
  pointer:Point;star:Point;light:number;lantern?:Point;walkMs:number;road?:Road;
  finale:ReturnType<typeof finale>;cubeY:number;cubeSize:number;yaw:number;spinAge:number;
};
export const portraitQuery='(max-aspect-ratio: 1/1)';
export const windowLight:Point=[702,194];
export { clamp, ease, mix };
export const screenPoint=({x,y,scale}:View,[u,v]:Point):Point=>[x+u*scale,y+v*scale];
// Match the runner, live footprints and exported tracks to the same view.
export const walkerScale=({width,height}:Screen)=>direction.walker*Math.min(height/91,width/76);

// The interaction holds at the end of the wave. Everything after it is
// measured from the second gesture, however long the visitor waits.
export const pushMs=1900, noticeAt=1300;
const waveAt=noticeAt+beats.wave;
export const hello=noticeAt+beats.hold;
export const sparkAt=noticeAt+beats.light, release=noticeAt+beats.end;
export const gatherMs=3000,descentMs=2400;
export const cycles=16;
export const probeMs=duration.probe;
export const runMs=duration.start+duration.run*cycles+duration.stop;
export const landing=release+gatherMs+direction.blackout+descentMs;
export const departure=landing+settleMs;
export const overlook=departure+probeMs+runMs/direction.strideRate;

// All closing cues are offsets from the last stride. The same instant
// ends the flying sprite and starts the solid pixel and its light wave.
const revealMs=5000, handoffMs=5860, finaleMs=6950;
export const end=overlook+finaleMs;
export const shots=[
  {name:'Harbor',ms:0,text:'A dragon girl gazes out over the harbor.'},
  {name:'Window',ms:pushMs+80,text:'She notices you by the window.'},
  {name:'Hello',ms:hello,text:'She smiles and waves. Scroll to follow her.'},
  {name:'Departure',ms:departure,text:'She shares one pixel. With her first steps, a world begins to grow.'},
  {name:'Islands',ms:overlook+4100,text:'Across the islands, her window lights up again.'},
  {name:'Pixel',ms:end,text:'Build your world. Open Playground or read the docs.'},
];

export function dolly(a:View,b:View,t:number):View{
  const scale=a.scale*(b.scale/a.scale)**t;
  const u=Math.abs(b.scale-a.scale)<.0001?t:(scale-a.scale)/(b.scale-a.scale);
  return {scale,x:mix(a.x,b.x,u),y:mix(a.y,b.y,u)};
}

function windowCamera(s:Screen,ms:number):View{
  const {width:w,height:h,portrait}=s;
  const far=Math.max(w/1672,h/941)*direction.harborZoom;
  const start={scale:far,x:(w-1672*far)*(portrait?.96:.81),y:(h-941*far)*.54};
  const scale=Math.min(h/228,w/(portrait?248:285))*direction.zoom;
  const end={scale,x:w*(portrait?.611:.536)-1406*scale,y:h*.484-516*scale};
  // Use more of the approach for motion, keeping peak zoom speed close
  // to the longer shot while the eyes begin to react on the way in.
  return dolly(start,end,ease(0,pushMs,ms));
}

// Relative to the last footstep. The camera, window light, 3D pixel and
// lettering all sample this clock, including while scrubbing backwards.
function finale(age:number){
  return {
    rise:ease(4250,6770,age),
    flight:ease(4500,handoffMs,age),
    lit:ease(handoffMs,6290,age),
    wave:ease(handoffMs,finaleMs,age),
    title:ease(5710,6470,age),
    links:ease(6040,6830,age),
  };
}

function islandCamera(s:Screen,rise:number):View{
  const {width:w,height:h,portrait}=s;
  const scale=direction.islandZoom*Math.min(Math.max(w/1672,h/941),w/(portrait?1060:640));
  const base={scale,x:portrait?w*.5-852*scale:(w-1672*scale)*.445,y:(h-941*scale)*.46};
  const span=Math.max(w*1.16,Math.min(w*1.45,h*1.46))*direction.islandZoom;
  const skyline=(portrait?.477:.343)+direction.finalTilt;
  return dolly(base,{x:(w-span)*(portrait?.54:.78),y:h*skyline,scale:span/1672},rise);
}

export function sample(s:Screen,ms:number,time:number,reduced:boolean,pointer:Point):Frame{
  const walkMs=ms-departure;
  const reveal=ms-overlook;
  const cue=finale(reveal);

  // Continuous camera progress and discrete scene selection have different
  // boundaries. Preserve both when scrubbing across a gesture hold.
  let position:number;
  if(ms<pushMs)position=ms/pushMs;
  else if(ms<release)position=1+ease(pushMs,hello,ms);
  else if(walkMs<0)position=2+(ms-release)/(departure-release);
  else if(reveal<0)position=3;
  else if(reveal<revealMs)position=3+ease(0,revealMs,reveal);
  else position=4+ease(revealMs,finaleMs,reveal);

  const shot=ms<pushMs?0:ms<waveAt?1:ms<release?2:position<3.77?3:cue.flight<1?4:5;
  const cubeY=s.height*(s.portrait?.186:.168);
  const cubeSize=clamp(Math.min(s.height*.068,s.width*.13),27,124)*direction.ember*mix(.28,1,cue.lit);
  return {...s,ms,time,shot,position,reduced,pointer,walkMs,light:0,star:[0,0],
    view:ms<release?windowCamera(s,ms):islandCamera(s,cue.rise),finale:cue,cubeY,cubeSize,yaw:0,spinAge:Infinity};
}
