import { anchor, poses } from '../landscape/layout';
import { ease, mix, sideActor, screenPoint, windowLight, type Frame, type Point } from '../story/shots';
import { stamp } from './beacon';
import type { LightBrush } from './brush';

export function inLantern(batch:LightBrush,f:Frame,wick:Point){
  const actor=sideActor(f);
  if(actor&&f.drawing)stamp(batch,f.drawing,...wick,actor.scale*7,(f.drawing.custom?1:.35)*(1-ease(0,.18,f.finale.carry)));
}

// The observed joint, mast, window and real title punctuation all come
// from this frame. A viewport resize or a reverse seek leaves no stale trail.
export function voyage(batch:LightBrush,f:Frame,wick:Point){
  const {carry,flight,lit}=f.finale;
  const {view,drawing,road}=f;
  if(!road||!drawing||!carry)return;
  const unit=Math.min(f.width,f.height);
  const tint=drawing.tint;
  const mast=poses.get('boat')!.hidden?wick:screenPoint(view,anchor('boat',[1138,632]));
  const window=poses.get('shop')!.hidden?mast:screenPoint(view,anchor('shop',windowLight));
  const end:Point=[f.cubeX,f.cubeY];
  function path(t:number):Point{
    const [a,b,k]=t<.46?[wick,mast,ease(0,.46,t)] as const:
      t<1?[mast,window,ease(.46,1,t)] as const:[window,end,t-1] as const;
    return [mix(a[0],b[0],k),mix(a[1],b[1],k)-unit*(t<.46?.115:.158)*Math.sin(Math.PI*k)];
  }
  const t=carry+flight;
  const [x,y]=path(t);
  const span=mix(mix(road.scale*7,unit*.039,ease(0,.36,carry)),f.cubeSize,flight);
  const pulse=ease(0,120,f.spinAge)*(1-ease(120,500,f.spinAge));
  const alpha=drawing.custom?1:1-lit;
  batch.ellipse(x,y,span*2.6,span*2.6,{color:tint,alpha:.68*(1-lit),falloff:2});
  stamp(batch,drawing,x,y,span*(1+.38*pulse),alpha);
  if(lit===1)return;
  for(let i=1;i<=34;i++){
    const k=1-i/35,u=t-i*.008;
    if(u<0)break;
    const [a,b]=path(u);
    const size=span*.25*k;
    batch.rect(a,b,size,size,{color:i%4?tint:0xfff2c7,alpha:k*(1-lit),rotation:2*u});
  }
  const glow=ease(.65,1,carry)*(1-ease(0,.55,flight));
  batch.ellipse(...window,view.scale*110,view.scale*96,{color:tint,alpha:glow*.8,falloff:2});
}
