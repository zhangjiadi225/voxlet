import { dawn, launch } from './stage/dawn';
import { Stage } from './stage';
import { across } from './stage/flight';
import { Landscape } from './landscape';
import { street } from './journey';
import { mount, type LiveStage } from './engine';
import { frameSkipped } from './story/assets';
import { byId,createControls } from './story/controls';
import { GlassSound } from './story/sound';
import { Transport } from './story/transport';
import { contacts,crouch,ease,introMs,introFade,prologueMs,sparkAt,landing,sample,portraitQuery,type Point } from './story/shots';

const previewSources=import.meta.env.DEV&&new URLSearchParams(location.search).has('director');
// Review the first beat at real speed without requiring a director export.
const firstAct=import.meta.env.DEV&&!previewSources&&new URLSearchParams(location.search).get('act')==='1';
const supportsGPU='gpu' in navigator&&!!navigator.gpu;
const reduce=matchMedia('(prefers-reduced-motion: reduce)');
const portrait=matchMedia(portraitQuery);
const light=byId<HTMLCanvasElement>('light');
const stage=new Stage(byId('set'));
let arrival: Awaited<ReturnType<typeof dawn>> | undefined;
const landscape=new Landscape();
let road: Awaited<ReturnType<typeof street>> | undefined;
const transport=new Transport(wake);
const events = new AbortController();
const { signal } = events;
const ui=createControls(transport,()=>{intro=0;ripple=undefined;transport.move(0)},turnPixel,wake,signal);
const audio=byId('sound');
const sound=new GlassSound();
let live:LiveStage|undefined;
let intro=previewSources?introMs:0;
let ripple:{origin:Point;start:number;sail:boolean}|undefined;
const sail=byId('sail');
const impacts=[...contacts,landing];
let prepared=false,closed=false;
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
  wake();
}
function wake(){
  if(!closed&&!document.hidden&&!raf)raf=requestAnimationFrame(render);
}
function fail(error:unknown){
  if(closed)return;
  close();
  ui.stage.dataset.engine='unavailable';
  ui.stage.hidden=true;
  document.body.classList.remove('in-passage','immersed','drawing');
  byId('workshop').hidden=true;
  const message=byId('unavailable');
  message.textContent=supportsGPU?
    'The live scene couldn’t load. Check your connection and WebGPU settings, then reload.':
    'This live scene requires a browser with WebGPU enabled.';
  message.hidden=false;
  console.error('Voxlet live playback failed',error);
}
function render(now:number){
  raf=0;
  if(!live||closed)return;
  try{draw(now,live);}
  catch(error){
    if(error===frameSkipped){last=0;wake();}
    else fail(error);
  }
}
function draw(now:number,engine:LiveStage){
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
          Math.min(prepared?introMs:prologueMs,intro+elapsed);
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
  if(f.ms&&ripple)ripple=undefined;
  if(spin&&!transport.complete){spin=0;spinStart=-Infinity;}
  // With motion disabled, a press toggles the windows instead of chasing
  // an animation clock that is intentionally stopped.
  f.spinAge=reduce.matches?(spin%2?800:Infinity):time-spinStart;
  f.yaw=.78+(spin-1+(reduce.matches?1:ease(0,spinMs,time-spinStart)))*Math.PI*.5;
  if(opening<introMs)launch(f,opening);
  // Before the first gap opens, the sky completely covers the harbor.
  let harbor;
  if(prepared&&(opening>prologueMs||f.ms>0)){
    f.road=road!.paint(f,density);
    harbor=stage.draw(f,density);
    f.flight=across(f);
  }
  arrival!.paint(f,opening,harbor);
  ui.display(f);
  // Keep the sill lit even between the palm fading and the side rig rising.
  const effects=!!f.intro||!!f.gift||!!f.ripple||!!f.light||f.ms>=crouch;
  light.classList.toggle('crossing',!!f.flight);
  if(effects)engine.draw(f);
  light.style.opacity=effects?'1':'0';
  if(import.meta.env.DEV){
    ui.stage.dataset.ms=String(Math.round(f.ms));
    ui.stage.dataset.intro=String(Math.round(opening));
  }
  if(!ui.dialog.open&&!transport.paused&&(transport.running||!f.reduced))wake();
  else last=0;
}
async function start(){
  if(!supportsGPU)throw Error('WebGPU unavailable');
  const engine=await mount(light,previewSources);
  if(closed){engine.close();return;}
  const opening = await dawn(byId('dawn')).catch(error => { engine.close(); throw error; });
  if (closed) { opening.close(); engine.close(); return; }
  arrival = opening;
  live=engine;
  ui.stage.dataset.engine='scene';
  if(!previewSources)wake();
  if(firstAct)return;
  await Promise.all([stage.mount(previewSources),landscape.mount(previewSources)]);
  if(closed)return;
  const world = await street(byId('street'), landscape, stage.cast);
  if (closed) { world.close(); return; }
  road = world;
  prepared=true;
  last=0;
  if(previewSources){
    const {attach}=await import('./director');
    if (closed) return;
    attach(transport,stage,landscape,engine);
  }
  ui.stage.dataset.stage=stage.status;
  ui.stage.dataset.world=landscape.status;
  wake();
}
window.addEventListener('pointermove',e=>{
  if(e.pointerType==='touch'||reduce.matches||transport.paused)return;
  aim[0]=2*e.clientX/innerWidth-1;
  aim[1]=2*e.clientY/innerHeight-1;
},{passive:true,signal});
ui.stage.addEventListener('click',e=>{
  if((e.target!==ui.stage&&e.target!==sail)||transport.ms||transport.running||intro<introMs)return;
  sound.hit(false);
  ripple=reduce.matches&&ripple?undefined:{
    origin:[e.clientX,e.clientY],start:time-(reduce.matches?375:0),sail:e.target===sail,
  };
  wake();
},{signal});
reduce.addEventListener('change',wake,{signal});
ui.dialog.addEventListener('close',()=>{last=0;wake();},{signal});
document.addEventListener('visibilitychange',()=>{
  if(document.hidden){cancelAnimationFrame(raf);raf=0;}
  else {last=0;wake();}
},{signal});
function close(){
  if(closed)return;
  closed=true;
  cancelAnimationFrame(raf);
  events.abort();
  audio.onclick=null;
  ui.close();stage.close();live?.close();landscape.close();sound.close();
  arrival?.close();road?.close();
  arrival=undefined;road=undefined;live=undefined;
}
window.addEventListener('pagehide',e=>{if(!e.persisted)close();},{signal});
if(import.meta.hot)import.meta.hot.dispose(close);
void start().catch(fail);
