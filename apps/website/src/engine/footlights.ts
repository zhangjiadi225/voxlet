import type {VoxletEffectCommand,VoxletEffectTrack} from '@voxlet/web-full/runtime';
import {cycle,duration,probeSteps} from '../dragon/timing';
import {cycles,landing,departure,direction,probeMs,walkerScale,type Frame} from '../story/shots';

// Anchor each spark to the evaluated boot, including during a seek.
// Time is on the film clock, so pausing or reversing never leaves a trail
// of effects running on a different clock.
export function footsteps(scale:number){
  const contacts=[landing,...probeSteps.map(([,plant])=>departure+plant)];
  for(let i=0;i<=cycles*2;i++)
    contacts.push(departure+probeMs+(duration.start+i*cycle/2)/direction.strideRate);
  return contacts.map((at,i)=>{
    const bone=i===1||i>=3&&i%2?'boot':'boot_far';
    const track:VoxletEffectTrack={durationMs:320,fadeOutMs:310,
      at:{actor:'walker',bone,offset:[1,0,-3.7]},depth:0,
      color:0xffda87,alpha:.76*Math.min(1,direction.light),
      effect:{kind:'burst',count:i<3?19:9,radius:scale*(i<3?10:7),width:scale*.44,seed:1531+i}};
    return {op:'play',id:'step_'+i,startMs:Math.round(at),tracks:[track]} as const;
  });
}

export function footlights(send:(command:VoxletEffectCommand)=>void){
  let list:ReturnType<typeof footsteps>=[];
  let scale=0;
  let last='';
  return (f:Frame,density:number)=>{
    if(!f.road||f.shot!==3||f.reduced||!direction.light){last='';return;}
    const size=walkerScale(f)*density;
    if(scale!==size){
      scale=size;
      list=footsteps(size);
      last='';
    }
    const hit=list.find(x=>x.startMs<=f.ms&&f.ms<x.startMs+x.tracks[0].durationMs);
    if(hit&&last!==hit.id)send(hit);
    last=hit?.id??'';
  };
}
