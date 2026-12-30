import { dawn, launch } from './stage/dawn';
import { Stage } from './stage';
import { across } from './stage/flight';
import { Landscape } from './landscape';
import { street } from './journey';
import { mount, type LiveStage } from './engine';
import { compatibilityLayer } from './engine/compatibility';
import { image } from './story/assets';
import { byId,createControls } from './story/controls';
import { GlassSound } from './story/sound';
import { Transport } from './story/transport';
import { contacts,crouch,ease,hello,introMs,introFade,prologueMs,sparkAt,landing,sample,sideActor,sillClip,portraitQuery,type Point } from './story/shots';

const previewSources=import.meta.env.DEV&&new URLSearchParams(location.search).has('director');
// Review the first beat at real speed without requiring a director export.
const firstAct=import.meta.env.DEV&&!previewSources&&new URLSearchParams(location.search).get('act')==='1';
const reduce=matchMedia('(prefers-reduced-motion: reduce)');
const portrait=matchMedia(portraitQuery);
const light=byId<HTMLCanvasElement>('light');
const stage=new Stage(byId('set'));
const arrival=dawn(byId('dawn'));
const landscape=new Landscape();
const compatibility=compatibilityLayer(light);
const paintStreet=street(byId('street'),landscape,stage.cast);
const transport=new Transport(wake);
const ui=createControls(transport,()=>{intro=0;ripple=undefined;transport.move(0)},turnPixel,wake);
const audio=byId('sound');
const sound=new GlassSound();
let live:LiveStage|undefined;
let intro=previewSources?introMs:0;
// The cast and distant islands have large synchronous decode steps. Let
// the ember have the first second. A scroll can end it on the next frame.
let onHarbor:(()=>void)|undefined;
let ripple:{origin:Point;start:number;sail:boolean}|undefined;
const sail=byId('sail');
const impacts=[...contacts,landing];
let issue='',prepared=false,closed=false;
let time=0,last=0,raf=0;
const spinMs=720;
let spin=0,spinStart=-Infinity;
const pointer:Point=[0,0],aim:Point=[0,0];
audio.hidden=!window.AudioContext;
audio.onclick=async()=>{
  try{
    await sound.toggle();
    audio.setAttribute('aria-pressed',String(sound.enabled));
  }catch{audio.hidden=true;}
};
function turnPixel(){
  if(!reduce.matches&&time-spinStart<spinMs)return;
  spin++;spinStart=time;
  sound.hit(true);
  if(live?.mode!=='scene'&&!reduce.matches)
    ui.pixel.animate([{transform:'rotate(0)'},{transform:'rotate(360deg)'}],{duration:spinMs,easing:'ease-in-out'});
  wake();
}
function wake(){
  if(!closed&&!document.hidden&&!raf)raf=requestAnimationFrame(render);
}
function fail(error:unknown){
  issue=String(error);
  stage.prepareFallback();
  live?.close();
  live=undefined;
  light.style.opacity='0';
}
function render(now:number){
  raf=0;
  const elapsed=last?Math.max(0,now-last):0;
  const dt=Math.min(100,elapsed);
  last=now;
  const before=transport.ms;
  if(!ui.dialog.open){
    if(!transport.paused&&!reduce.matches)time+=dt;
    if(firstAct){
      // A scroll or the play control replays just this shot in the review link.
      if(transport.running||transport.ms){transport.move(0);intro=0}
      if(!transport.paused)intro=reduce.matches?0:(intro+elapsed)%(prologueMs+550);
    }else{
      if(!transport.paused){
        // If a visitor moves during the reveal, start the push immediately
        // and let the opening fade across it rather than cutting to the room.
        intro=previewSources||reduce.matches||transport.ms>=introFade?introMs:
          Math.min(prepared?introMs:introMs*.74,intro+elapsed);
      }
      if(prepared)transport.advance(dt,reduce.matches);
    }
    for(const n of [0,1])pointer[n]+=(aim[n]-pointer[n])*(1-Math.exp(-dt/125));
  }
  if(!reduce.matches&&transport.ms>before){
    if(before<sparkAt&&transport.ms>=sparkAt)sound.hit(false);
    if(impacts.some(at=>before<at&&transport.ms>=at))sound.hit(true);
  }
  const width=ui.stage.clientWidth,height=ui.stage.clientHeight;
  if(!width||!height)return;
  const density=Math.min(devicePixelRatio,2,1920/Math.max(width,height));
  const f=sample({width,height,portrait:portrait.matches},transport.ms,time,reduce.matches,pointer);
  ui.prepare(f);

  if(ripple&&!f.ms&&time-ripple.start<1080)f.ripple={origin:ripple.origin,age:time-ripple.start,sail:ripple.sail};
  const opening=firstAct?Math.min(prologueMs,intro):intro;
  arrival.paint(f,opening,prepared);
  if(f.ms&&ripple)ripple=undefined;
  if(spin&&!transport.complete){spin=0;spinStart=-Infinity;}
  // With motion disabled, a press toggles the windows instead of chasing
  // an animation clock that is intentionally stopped.
  f.spinAge=reduce.matches?(spin%2?800:Infinity):time-spinStart;
  f.yaw=.78+(spin-1+(reduce.matches?1:ease(0,spinMs,time-spinStart)))*Math.PI*.5;
  if(opening<introMs)launch(f,opening);
  // Before the first gap opens, the sky completely covers the harbor.
  if(prepared&&(opening>prologueMs||f.ms>0)){
    if(onHarbor){onHarbor();onHarbor=undefined;}
    if(live?.mode!=='scene'&&f.ms>1100&&f.ms<hello)stage.prepareFallback();
    const native=live?.mode==='scene';
    f.road=paintStreet(f,native,density);
    stage.draw(f,density);
    f.flight=across(f,native);
  }
  ui.display(f);
  let rendered=false;
  // Keep the sill lit even between the palm fading and the side rig rising.
  const effects=!!f.intro||!!f.gift||!!f.ripple||!!f.light||f.ms>=crouch;
  const actor=sideActor(f);
  light.classList.toggle('crossing',!!f.flight);
  light.style.clipPath=sillClip(f);
  if(live&&effects&&(!actor||live.mode==='scene')){
    try{rendered=live.draw(f)}catch(e){fail(e)}
  }
  light.style.opacity=rendered?'1':'0';
  ui.showPeriod(f,rendered&&live?.mode==='scene');
  const replacement=!rendered&&effects&&actor;
  compatibility(!rendered&&effects?f:undefined,replacement?stage.prepareFallback():undefined);
  ui.pixel.classList.toggle('live-cube',!!f.drawing?.custom||rendered&&live?.mode==='scene'&&f.shot===5);
  if(import.meta.env.DEV){
    ui.stage.dataset.ms=String(Math.round(f.ms));
    ui.stage.dataset.intro=String(Math.round(opening));
  }
  if(!ui.dialog.open&&!transport.paused&&(transport.running||!f.reduced))wake();
  else last=0;
}
async function start(){
  wake();
  await stage.prepare((img,room)=>{arrival.city(img,room);wake()},previewSources);
  if(closed)return;
  if(!firstAct)landscape.load(image('islands'));
  prepared=true;
  wake();
  try{
    live=await mount(light,previewSources);
    if(closed){live.close();return;}
    if(live.mode!=='scene')stage.prepareFallback();
  }catch(e){fail(e);}
  if(closed)return;
  ui.stage.dataset.engine=live?.mode??'poster';
  wake();
  if(firstAct)return;
  if(!previewSources&&intro<=prologueMs){
    await new Promise<void>(resolve=>{onHarbor=resolve});
    if(closed)return;
  }
  await Promise.all([
    live?stage.mount(previewSources).catch(e=>stage.fallbackMode(e)):stage.fallbackMode(issue),
    landscape.mount(!!live,previewSources,wake),
  ]);
  if(previewSources){
    const {attach}=await import('./director');
    attach(transport,stage,landscape,live);
  }
  ui.stage.dataset.stage=stage.status;
  ui.stage.dataset.world=landscape.status;
  wake();
}
window.addEventListener('pointermove',e=>{
  if(e.pointerType==='touch'||reduce.matches||transport.paused)return;
  aim[0]=2*e.clientX/innerWidth-1;
  aim[1]=2*e.clientY/innerHeight-1;
},{passive:true});
ui.stage.addEventListener('click',e=>{
  if((e.target!==ui.stage&&e.target!==sail)||transport.ms||transport.running||intro<introMs)return;
  sound.hit(false);
  ripple=reduce.matches&&ripple?undefined:{
    origin:[e.clientX,e.clientY],start:time-(reduce.matches?375:0),sail:e.target===sail,
  };
  wake();
});
reduce.addEventListener('change',wake);
ui.dialog.addEventListener('close',()=>{last=0;wake();});
document.addEventListener('visibilitychange',()=>{
  if(document.hidden){cancelAnimationFrame(raf);raf=0;}
  else {last=0;wake();}
});
function close(){
  closed=true;
  onHarbor?.();
  cancelAnimationFrame(raf);
  ui.close();stage.close();live?.close();landscape.close();sound.close();
}
window.addEventListener('pagehide',e=>{if(!e.persisted)close();});
if(import.meta.hot)import.meta.hot.dispose(close);
void start().catch(error=>{
  ui.stage.dataset.stage=String(error);
  console.error('Unable to prepare the harbor',error);
  byId('enter').hidden=true;
});
