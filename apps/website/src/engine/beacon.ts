import type { Drawing } from '../light';
import { random } from '../journey/random';
import { firstLight } from '../stage/dawn';
import { clamp, ease, hello, introMs, leap, mix, screenPoint, turnAt, type Frame } from '../story/shots';
import type { LightBrush } from './brush';

export function stamp(batch:LightBrush,art:Drawing,x:number,y:number,width:number,alpha=1){
  if(width<=0||alpha<=0||!art.points.length)return;
  const cell=width/9;
  for(const p of art.points){
    batch.rect(x+p.x*cell,y+p.y*cell,cell*1.02,cell*1.02,{color:p.color,alpha});
  }
}

export function halo(batch:LightBrush,x:number,y:number,size:number,color:number,alpha:number){
  batch.ellipse(x,y,size*2.6,size*2.6,{color,alpha:alpha*.41,falloff:2});
  batch.ellipse(x,y,size,size,{color,alpha:alpha*.61,falloff:2});
}

export function harborLight(batch:LightBrush,f:Frame,native:boolean){
  const {width:w,height:h,flight,view,ms}=f;
  const unit=Math.min(w,h);
  if(f.intro){
    const {progress:t,age}=f.intro;
    const {cubeX:x,cubeY:y,cubeSize:size}=f;
    for(let i=1;t>0&&i<42;i++){
      const k=i/42;
      if(t<k*.132)break;
      const [u,v]=firstLight(f,t-k*.132);
      const d=size*(1-k)*.48;
      batch.rect(u+(random(i)-.5)*k*22,v+(random(i+11)-.5)*k*22,d,d,
        {color:i%4?0xffb039:0xffeeab,alpha:(1-k)*(1-ease(.83,1,t))});
    }
    const pulse=Math.sin(Math.PI*ease(235,970,age));
    halo(batch,x,y,size*(1.85+.42*pulse+ease(.72,1,t)*4),0xff9b36,.68+.18*pulse);
    if(!t){
      for(let i=0;i<11;i++){
        const angle=i*2.4+f.yaw*.65;
        const r=size*(.8+.8*random(i)+.9*pulse);
        const side=Math.max(1,size*(.055+.075*random(i+17)));
        batch.rect(x+Math.cos(angle)*r,y+Math.sin(angle)*r,side,side,
          {color:0xffcf73,alpha:pulse*.84,rotation:angle});
      }
    }
  }
  if(f.intro&&f.intro.progress>0){
    const t=f.intro.progress;
    const {scale:s}=view;
    const fade=1-ease(.89,1,t);
    if(f.train){
      const [x,y]=f.train;
      const on=ease(.24,.37,t)*fade;
      halo(batch,x,y,s*23,0xffb856,on);
      for(let i=0;i<10;i++){
        const u=x+s*(48+i*15);
        batch.rect(u,y-s*(13+i*3.1),s*8,s*12,{color:0xffe898,alpha:on*ease(.32+i*.017,.42+i*.017,t)*.63});
      }
    }
    for(let i=0;i<17;i++){
      const k=i/16;
      const [x,y]=screenPoint(view,[58+576*k,855-226*k+37*k*k]);
      const power=ease(.19+.27*k,.31+.27*k,t)*fade;
      halo(batch,x,y,s*12,0xffb245,power*.6);
      batch.rect(x,y,s*3.5,s*2.6,{color:0xffdb85,alpha:power});
    }
    if(f.lamp)halo(batch,...f.lamp,44*s,0xffb844,ease(.8,.98,t)*(1-ease(introMs-270,introMs,f.intro.age)));
  }
  if(f.ripple&&ms===0){
    const {origin,age,sail}=f.ripple;
    const [x,y]=sail&&f.sail?f.sail:origin;
    for(let ring=0;ring<3;ring++){
      const k=clamp((age-ring*115)/840);
      if(k<=0||k>=1)continue;
      const r=unit*(sail?.27:.135)*(1-(1-k)**2);
      const alpha=Math.sin(Math.PI*k);
      for(let i=0;i<46;i++){
        const angle=i*2.4+ring;
        batch.rect(x+r*Math.cos(angle),y+r*.215*Math.sin(angle),unit*(.009+.023*random(i)),1.8,
          {color:ring===1?0xff9373:0xffdf9f,alpha:alpha*(.35+.51*random(i+83))});
      }
      if(sail&&f.lamp)halo(batch,...f.lamp,view.scale*32,0xffc366,alpha*.42);
    }
  }
  if(f.sill&&ms>hello&&ms<leap){
    // The light on the ledge carries the eye across the turn below it.
    const [x,y]=f.sill;
    const fill=ease(hello+320,turnAt-90,ms)*(1-ease(turnAt+85,leap,ms));
    const r=view.scale*42;
    batch.ellipse(x,y,r*2,r*1.15,{color:f.drawing?.tint??0xffbc49,alpha:fill*.71,falloff:1.6});
  }
  if(f.gift&&f.cubeSize>0){
    const {cubeSize:d,cubeX:x,cubeY:y}=f;
    halo(batch,x,y,d*1.45,0xffbd53,.9);
    if(!native)batch.rect(x,y,d*.65,d*.65,{color:0xffbd45,rotation:f.yaw});
  }
  if(!flight){
    palmLight(batch,f);
    return;
  }
  const tint=f.drawing?.tint??0xffbb55;
  for(const [i,pad] of flight.pads.entries()){
    const {age,x,y,size,load,lift:t,solid}=pad;
    if(age<=-385||age>=592)continue;
    const d=size*12;
    halo(batch,x,y,d,tint,solid*(.32+.6*load));
    if(!native||i<flight.pads.length-1){
      batch.rect(x,y+d*.45,d,d*.9,{color:0xd87529,alpha:solid,depth:.95});
      batch.rect(x-d*.11,y+d*.37,d*.78,d*.72,{color:tint,alpha:solid,depth:.94});
      batch.rect(x,y+d*.12,d,d*.24,{color:0xfff7c5,alpha:solid,depth:.93});
    }
    // A tread resolves from the dark, compresses and sheds its pieces
    // only after the toe leaves. No particles drift over the silhouette.
    for(let j=0;j<20;j++){
      const u=random(i*51+j),v=random(i*24+j+41);
      const k=clamp((age-178-u*72)/337);
      const scatter=(1-t)**2+k*k;
      const px=x+d*((j%5-2)*.2+scatter*(u*2.4-.79));
      const py=y+d*(Math.floor(j/5)*.22+scatter*(1.2+v*2)-k*(.52+v));
      const s=d*.18*(1-k*k);
      const alpha=(1-k)*Math.max(t*(1-t)*3,ease(175,260,age));
      batch.rect(px,py,s,s,{color:j%3?tint:0xffefb5,alpha,rotation:scatter*(u-.5)*6,depth:.92});
    }
  }
}

function palmLight(batch:LightBrush,f:Frame){
  const {drawing,ms,view,width:w}=f;
  if(!drawing||!f.light)return;
  const [x,y]=f.star;
  const d=mix(Math.min(40*view.scale,w*.16),view.scale*2.84*7,ease(hello+90,turnAt,ms));
  const strength=f.light*ease(0,3,drawing.points.length);
  halo(batch,x,y,d*.91,drawing.tint,strength);
  if(strength>0){
    const [faceX,faceY]=screenPoint(view,[1398,538]);
    const spill=strength*(.055+.17*ease(0,53,drawing.points.length))*(1-ease(hello,turnAt,ms));
    batch.ellipse(faceX,faceY,view.scale*116,view.scale*107,
      {color:drawing.tint,alpha:spill,falloff:1.7});
    if(f.sill)batch.ellipse(x,f.sill[1],view.scale*128,view.scale*23,
      {color:drawing.tint,alpha:spill*1.35,falloff:1.8});
  }
  stamp(batch,drawing,x,y,d,f.light);
}
