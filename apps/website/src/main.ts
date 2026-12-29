import { reveal } from './stage/air';
import { Stage } from './stage';
import { Landscape } from './landscape';
import { street } from './journey';
import { mount, type LiveStage } from './engine';
import { compatibilityLayer } from './engine/compatibility';
import { image } from './story/assets';
import { byId,createControls } from './story/controls';
import { GlassSound } from './story/sound';
import { Transport } from './story/transport';
import { ease,sparkAt,landing,sample,portraitQuery,type Point } from './story/shots';

const previewSources=import.meta.env.DEV&&new URLSearchParams(location.search).has('director');
const reduce=matchMedia('(prefers-reduced-motion: reduce)');
const portrait=matchMedia(portraitQuery);
const light=byId<HTMLCanvasElement>('light');
const curtain=byId<HTMLCanvasElement>('dissolve');
const stage=new Stage(byId('set'),curtain);
const landscape=new Landscape(image('islands'));
const paintStreet=street(byId('street'),curtain,landscape,stage.cast);
const transport=new Transport(wake);
const ui=createControls(transport,()=>transport.move(0),turnPixel);
const audio=byId('sound');
const sound=new GlassSound();
let live:LiveStage|undefined, compatibility:ReturnType<typeof compatibilityLayer>|undefined;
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
  if(prepared&&!closed&&!document.hidden&&!raf)raf=requestAnimationFrame(render);
}
function fail(error:unknown){
  issue=String(error);
  stage.prepareFallback();
  live?.close();
  live=undefined;
  compatibility??=compatibilityLayer(light);
}
function render(now:number){
  raf=0;
  const dt=last?Math.min(64,Math.max(0,now-last)):0;
  last=now;
  const before=transport.ms;
  if(!ui.dialog.open){
    if(!transport.paused&&!reduce.matches)time+=dt;
    transport.advance(dt,reduce.matches);
    for(const n of [0,1])pointer[n]+=(aim[n]-pointer[n])*(1-Math.exp(-dt/125));
  }
  if(!reduce.matches&&transport.ms>before){
    if(before<sparkAt&&transport.ms>=sparkAt)sound.hit(false);
    if(before<landing&&transport.ms>=landing)sound.hit(true);
  }
  const width=ui.stage.clientWidth,height=ui.stage.clientHeight;
  if(!width||!height)return;
  const density=Math.min(devicePixelRatio,2,1920/Math.max(width,height));
  const f=sample({width,height,portrait:portrait.matches},transport.ms,time,reduce.matches,pointer);
  if(spin&&!transport.complete){spin=0;spinStart=-Infinity;}
  // With motion disabled, a press toggles the windows instead of chasing
  // an animation clock that is intentionally stopped.
  f.spinAge=reduce.matches?(spin%2?800:Infinity):time-spinStart;
  f.yaw=.78+(spin-1+(reduce.matches?1:ease(0,spinMs,time-spinStart)))*Math.PI*.5;
  f.road=paintStreet(f,live?.mode==='scene',density,()=>stage.freeze(f,density));
  stage.draw(f,density);
  ui.display(f);
  let rendered=false;
  if(live){
    reveal(light,stage.cast,f);
    if(f.light||f.shot>=3||!light.style.opacity){
      try{rendered=live.draw(f);}catch(e){fail(e);}
    }
    light.style.opacity=rendered?'1':'0';
  }
  compatibility?.(f);
  ui.pixel.classList.toggle('live-cube',rendered&&live?.mode==='scene'&&f.shot===5);
  if(import.meta.env.DEV)ui.stage.dataset.ms=String(Math.round(f.ms));
  if(!ui.dialog.open&&!transport.paused&&(transport.running||!f.reduced))wake();
}
async function start(){
  await stage.prepare();
  prepared=true;
  wake();
  try{
    live=await mount(light,previewSources);
    if(closed){live.close();return;}
    if(live.mode!=='scene')stage.prepareFallback();
  }catch(e){fail(e);}
  await Promise.all([
    live?stage.mount(previewSources).catch(e=>stage.fallbackMode(e)):stage.fallbackMode(issue),
    landscape.mount(!!live,previewSources,wake),
  ]);
  if(previewSources){
    const {attach}=await import('./director');
    attach(transport,stage,landscape,live);
  }
  ui.stage.dataset.engine=live?.mode??'poster';
  ui.stage.dataset.stage=stage.status;
  ui.stage.dataset.world=landscape.status;
  wake();
}
window.addEventListener('pointermove',e=>{
  if(e.pointerType==='touch'||reduce.matches||transport.paused)return;
  aim[0]=2*e.clientX/innerWidth-1;
  aim[1]=2*e.clientY/innerHeight-1;
},{passive:true});
new ResizeObserver(wake).observe(ui.stage);
reduce.addEventListener('change',wake);
ui.dialog.addEventListener('close',()=>{last=0;wake();});
document.addEventListener('visibilitychange',()=>{
  if(document.hidden){cancelAnimationFrame(raf);raf=0;}
  else {last=0;wake();}
});
function close(){
  closed=true;
  cancelAnimationFrame(raf);
  stage.close();live?.close();landscape.close();sound.close();
}
window.addEventListener('pagehide',e=>{if(!e.persisted)close();});
if(import.meta.hot)import.meta.hot.dispose(close);
void start();
