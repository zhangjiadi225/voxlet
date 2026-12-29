import type {VoxletEffectCommand,VoxletEffectTrack} from '@voxlet/web-full/runtime';
import {cycle} from '../dragon/timing';
import {contacts,cycles,landing,direction,walkerScale,type Frame} from '../story/shots';

// Anchor each spark to the evaluated boot, including during a seek.
// Time is on the film clock, so pausing or reversing never leaves a trail
// of effects running on a different clock.
export function footsteps(scale:number){
  const bridge=Array.from({length:cycles*2+1},(_,i)=>landing+i*cycle/2/direction.strideRate);
  return [...contacts,...bridge].map((at,index)=>{
    const i=at<landing?index:index-contacts.length;
    const strong=at>=landing?i<3:i===contacts.length-1;
    const bone=i%2?'boot_far':'boot';
    const track:VoxletEffectTrack={durationMs:320,fadeOutMs:310,
      at:{actor:'walker',bone,offset:[1,0,-3.7]},depth:0,
      color:0xffda87,alpha:.76*Math.min(1,direction.light),
      effect:{kind:'burst',count:strong?19:9,radius:scale*(strong?10:7),width:scale*.44,seed:1531+i}};
    return {op:'play',id:'step_'+index,startMs:Math.round(at),tracks:[track]} as const;
  });
}

export function footlights(send:(command:VoxletEffectCommand)=>void){
  let list:ReturnType<typeof footsteps>=[];
  let scale=0;
  let last='';
  return (f:Frame,density:number)=>{
    if((!f.flight&&f.walkMs<0)||f.reduced||!direction.light){last='';return;}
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
