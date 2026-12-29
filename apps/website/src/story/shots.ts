import defaults from './direction.json';
import { beats } from '../stage/greeting/timing';
import { clamp, ease, mix, type Point } from './curves';
import { duration } from '../dragon/timing';
import type { Road } from '../journey';
import type { Flight } from '../stage/flight';
import type { Drawing } from '../light';
import type { LightBrush } from '../engine/brush';

export const direction=Object.freeze(defaults);
export const referenceScreen={width:1672,height:941,portrait:false};
export type { Point };
export type View={x:number;y:number;scale:number};
type Screen={width:number;height:number;portrait:boolean};
export type Frame=Screen & {
  ms:number;time:number;shot:number;position:number;view:View;reduced:boolean;
  sail?:Point;train?:Point;lamp?:Point;sill?:Point;
  pointer:Point;star:Point;light:number;walkMs:number;road?:Road;
  fragments?:(batch:LightBrush)=>void;
  flight?:Flight; gift?:boolean; drawing?:Drawing; intro?:{age:number;progress:number;start:Point}; ripple?:{origin:Point;age:number;sail:boolean};
  finale:ReturnType<typeof finale>;cubeX:number;cubeY:number;cubeSize:number;yaw:number;spinAge:number;
};
// The only facing change happens outside both camera frustums.
export const sideActor=(f:Frame)=>f.flight??(f.ms>=arrival?f.road:undefined);
export const portraitQuery='(max-aspect-ratio: 1/1)';
export const windowLight:Point=[702,194];
export { clamp, ease, mix };
export const screenPoint=({x,y,scale}:View,[u,v]:Point):Point=>[x+u*scale,y+v*scale];
// Match the runner, live footprints and exported tracks to the same view.
export const walkerScale=({width,height}:Screen)=>direction.walker*Math.min(height/91,width/76);

// Sample the same gesture through the palm turn. The visitor can hold
// the last pose for any length of time before the next clock tick.
export const prologueMs=1000, introMs=prologueMs+2250, introFade=440, pushMs=1170, noticeAt=420;
export const offerAt=2570, hello=3450;
const gestureRate=beats.hold/(offerAt-noticeAt);
export const greetingTime=(ms:number)=>ms<offerAt?(ms-noticeAt)*gestureRate:beats.hold+ms-offerAt;
export const sparkAt=offerAt+beats.light-beats.hold;
export const crouch=hello+300, turnAt=hello+820, leap=hello+1300, contact=leap+640;
export function sillClip(f:Frame){
  return f.sill&&f.ms>=crouch&&f.ms<leap+40?'inset(0 0 '+Math.max(0,f.height-f.sill[1])+'px 0)':'';
}
export const stepMs=duration.run/2, contacts=Array.from({length:6},(_,i)=>contact+i*stepMs);
export const departure=leap, release=leap+210, lastStep=contacts[contacts.length-1];
export const exitAt=lastStep+660, dark=exitAt+100, seedAt=dark+160;
export const worldAt=seedAt+590, arrival=hello+5340, landing=hello+6400;
export const bridgeStart=(s:Screen)=>({
  x:s.width*(s.portrait?.395:.36),
  ground:s.height*(direction.bridgeY-(s.portrait?.105:.07)),
  scale:walkerScale(s),
});
export const cycles=6;
export const runMs=duration.run*cycles+duration.stop;
export const overlook=landing+runMs/direction.strideRate;

// All closing cues are offsets from the last stride. The same instant
// ends the flying sprite and starts the solid pixel and its light wave.
const revealMs=1580, handoffMs=2540, finaleMs=3340;
export const end=overlook+finaleMs;
export const shots=[
  {name:'Harbor',ms:0,text:'A dragon girl gazes over the harbor. Tap the red sail, or scroll to meet her.'},
  {name:'Window',ms:pushMs,text:'She notices you by the window.'},
  {name:'Hello',ms:hello,text:'Draw a light in her hand, or scroll to use the star.'},
  {name:'Departure',ms:departure,text:'She races up a path of light as the harbor scatters into darkness.'},
  {name:'Islands',ms:landing,text:'Your light grows into a world. She lands and runs toward a red sail.'},
  {name:'Pixel',ms:end,text:'Build your world. Open Playground or read the docs.'},
];

export function dolly(a:View,b:View,t:number):View{
  const scale=a.scale*(b.scale/a.scale)**t;
  const u=Math.abs(b.scale-a.scale)<.0001?t:(scale-a.scale)/(b.scale-a.scale);
  return {scale,x:mix(a.x,b.x,u),y:mix(a.y,b.y,u)};
}

export const pullback=(ms:number)=>ease(hello+100,leap+45,ms);

function windowCamera(s:Screen,ms:number):View{
  const {width:w,height:h,portrait}=s;
  const far=Math.max(w/1672,h/941)*direction.harborZoom;
  const start={scale:far,x:(w-1672*far)*(portrait?.96:.81),y:(h-941*far)*.54};
  const scale=Math.min(h/228,w/(portrait?248:285))*direction.zoom;
  const end={scale,x:w*(portrait?.611:.536)-1406*scale,y:h*.484-516*scale};
  const portraitView=dolly(start,end,ease(0,pushMs,ms));
  const close=Math.min(h/(portrait?470:249),w/(portrait?278:535));
  const palm={scale:close,x:w*(portrait?.665:.744)-1406*close,y:h*(portrait?.306:.46)-516*close};
  const framing=dolly(portraitView,palm,ease(offerAt-610,hello,ms));
  // On a tall screen the harbor crop puts the sill in the centre. Ease
  // it right during the pullback to give the diagonal run room to travel.
  const exit=portrait?{...start,x:clamp(w*.748-1416*far,w-1672*far,0)}:start;
  return dolly(framing,exit,pullback(ms));
}

// Relative to the last footstep. The camera, window light, 3D pixel and
// lettering all sample this clock, including while scrubbing backwards.
function finale(age:number){
  return {
    wide:ease(-910,1330,age),
    home:ease(-1000,1580,age),
    carry:ease(1450,2110,age),
    rise:ease(860,3060,age),
    flight:ease(2110,handoffMs,age),
    lit:ease(handoffMs,2840,age),
    wave:ease(handoffMs,finaleMs,age),
    title:ease(1910,2650,age),
    links:ease(2460,3230,age),
  };
}

function islandCamera(s:Screen,rise:number):View{
  const {width:w,height:h,portrait}=s;
  const scale=direction.islandZoom*Math.min(w/(portrait?1040:1500),h/1110);
  const berth={scale,x:w*(portrait?.685:.66)-1043*scale,y:h*.62-676*scale};
  const end=direction.islandZoom*Math.min(w/(portrait?1260:1420),h/1610);
  return dolly(berth,{scale:end,x:w*.5-815*end,y:h*(.73+direction.finalTilt)-676*end},rise);
}

export function sample(s:Screen,ms:number,time:number,reduced:boolean,pointer:Point):Frame{
  const walkMs=ms-landing;
  const reveal=ms-overlook;
  const cue=finale(reveal);

  // Continuous camera progress and discrete scene selection have different
  // boundaries. Preserve both when scrubbing across a gesture hold.
  let position:number;
  if(ms<pushMs)position=ms/pushMs;
  else if(ms<hello)position=1+ease(pushMs,hello,ms);
  else if(walkMs<0)position=2+(ms-hello)/(landing-hello);
  else if(reveal<0)position=3;
  else if(reveal<revealMs)position=3+ease(0,revealMs,reveal);
  else position=4+ease(revealMs,finaleMs,reveal);

  const shot=ms<pushMs?0:ms<offerAt?1:ms<departure?2:ms<landing?3:cue.flight<1?4:5;
  const cubeY=s.height*(s.portrait?.23:.215);
  const cubeSize=clamp(Math.min(s.height*.068,s.width*.13),27,124)*direction.ember*mix(.28,1,cue.lit);
  return {...s,ms,time,shot,position,reduced,pointer,walkMs,light:0,star:[0,0],
    view:ms<dark?windowCamera(s,ms):islandCamera(s,cue.rise),finale:cue,cubeX:s.width*.5,cubeY,cubeSize,yaw:0,spinAge:Infinity};
}
