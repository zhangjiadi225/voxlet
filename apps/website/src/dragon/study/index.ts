import init,* as wasm from '@voxlet/web-full/wasm';
import binary from '@voxlet/web-full/wasm/voxlet_ffi_bg.wasm?url';
import { authorEntity, projectWorld, stepObserved, VoxletEffects, type VoxletHostPacket } from '@voxlet/web-full/runtime';
import { imageUrl } from '../../story/assets';
import { lanternGlow } from '../light';
import { Atlas } from '../atlas';
import { standing } from './stand';
import { running } from './run';
import { volume, type KeyPose } from './volume';

export async function study(){
  const stage=document.querySelector('main')!;
  stage.classList.add('study');
  const canvas=document.querySelector('canvas')!;
  canvas.setAttribute('aria-label','Starbridge Courier · Drag for parallax. Scroll to zoom.');
  const status=document.querySelector('p')!;
  const toolbar=document.querySelector('nav')!;
  toolbar.setAttribute('aria-label','Key poses');
  toolbar.replaceChildren();
  const original=new Image();
  original.src=imageUrl('courier');
  await Promise.all([init({module_or_path:binary}),original.decode()]);
  const art=new Atlas(original);
  const query=new URLSearchParams(location.search);
  let compare=query.has('compare');
  const ref=document.createElement('figure');
  const label=document.createElement('div');
  label.className='labels';
  label.innerHTML='<span>D · 原画</span><span>Voxlet · 实时渲染</span>';
  original.alt='D · 星桥信使原画';
  ref.append(original);
  stage.append(ref,label);
  const engine=await wasm.WasmVoxletEngine.createOnCanvas(canvas,1);
  const send=(packet:VoxletHostPacket)=>engine.sendPacket(JSON.stringify(packet));
  const models=new Map<KeyPose,Uint8Array>();
  let pose:KeyPose=standing, yaw=0, pitch=0, zoom=1;
  const controls=new Map<KeyPose,HTMLButtonElement>();
  function draw() {
    const h=canvas.height, w=canvas.width;
    const still=pose===standing;
    const span=(compare?(still?1024:744)/pose.unit:
      Math.max(still?70:57,(still?51:55)*h/w))/zoom;
    const s=h/span;
    const centreX=compare?(still?375:1147):pose.origin[0]+pose.unit*(still?-.25:1);
    const centreY=compare?(still?512:464):pose.origin[1]-pose.unit*(still?29.7:23.8);
    const x=(centreX-pose.origin[0])/pose.unit+(zoom-1)*(still?1.1:5.95);
    const z=(pose.origin[1]-centreY)/pose.unit+(zoom-1)*(still?8.93:7.42);
    if(compare){
      const ratio=canvas.clientHeight/(span*pose.unit);
      original.style.width=1536*ratio+'px';
      original.style.left=canvas.clientWidth/2-(pose.origin[0]+x*pose.unit)*ratio+'px';
      original.style.top=canvas.clientHeight/2-(pose.origin[1]-z*pose.unit)*ratio+'px';
    }
    send({cmd:'setCamera',yaw_rad:yaw,pitch_rad:pitch,ortho_height_voxels:span,target:[x,0,z]});
    const light=new VoxletEffects(w,h);
    light.ellipse(w/2-x*s,h/2+s*z,s*18,s*1.12,{color:0x010321,alpha:.94,falloff:1.54});
    stepObserved(engine,0,frame=>{
      lanternGlow(frame,light,'keeper',s,.62);
      const wick=frame.actors[0]?.bones.find(node=>node.id==='wick');
      const at=wick&&projectWorld(frame,wick.position);
      if(at) {
        const x=at[0]*w, y=at[1]*h;
        const direction=still?1:-1;
        const sparks=[[3.8,-1.1,.18],[4.5,-2.3,.21],[3.7,1.2,.15],[4.2,2.3,.12],
          [5.6,.3,.24],[5.2,1.8,.15],[5.6,-1.65,.13],[4.4,.4,.08],[3.5,2.6,.1],
          [-3.6,.5,.12],[-3.81,-.52,.19],[-4.1,2.42,.13],[4.6,3.18,.11],[6.08,2.5,.1]];
        for (const [u,v,size] of sparks) {
          const a=x+direction*u*s, b=y+v*s;
          light.ellipse(a,b,size*s*3,size*s*3,{color:0xff871c,alpha:.51,falloff:1.7});
          light.rect(a,b,size*s,size*s,{color:0xffdb72,alpha:.97});
        }
      }
      return light;
    });
  }
  function resize(){
    stage.classList.toggle('compare',compare);
    const ratio=pose===standing?750/1024:750/744;
    const width=Math.min(innerWidth*.478,innerHeight*.816*ratio);
    stage.style.setProperty('--plate-w',width+'px');
    stage.style.setProperty('--plate-h',width/ratio+'px');
    compareButton.setAttribute('aria-pressed',String(compare));
    const dpr=Math.min(2,2240/Math.max(canvas.clientHeight,canvas.clientWidth));
    canvas.width=Math.round(canvas.clientWidth*dpr);
    canvas.height=Math.round(canvas.clientHeight*dpr);
    engine.resize(canvas.width,canvas.height);
    draw();
  }
  function show(next:KeyPose){
    pose=next;
    let bytes=models.get(pose);
    if(!bytes) {
      const {files}=authorEntity(wasm,{op:'scene',sources:{keeper:volume(art,pose)},
        cast:{id:'study_'+pose.name,assets:{keeper:{directory:'keeper',rep:'study'}},
          actors:{keeper:{asset:'keeper'}},cameras:[{id:'main',name:'Key pose',target:[0,0,29],yaw_rad:0,pitch_rad:0,ortho_height_voxels:70}]}});
      bytes=files.get('scene.vxc')!;
      models.set(pose,bytes);
    }
    engine.loadVxc(bytes);
    send({cmd:'setRenderStyle',transparent_bg:true,sprite_lighting:0,parallax_strength:0,dof_strength:0});
    send({cmd:'setSurfelStyle',outline:false,lod_bias:1,use_compute_skin:true});
    yaw=pitch=0;
    zoom=1;
    controls.forEach((button,key)=>button.setAttribute('aria-pressed',String(key===pose)));
    resize();
    status.hidden=true;
  }
  function button(label:string,action:()=>void) {
    const button=document.createElement('button');
    button.textContent=label;
    button.onclick=action;
    toolbar.append(button);
    return button;
  }
  const add=(pose:KeyPose,label:string)=>controls.set(pose,button(label,()=>{
    if(models.has(pose)){show(pose);return;}
    const control=controls.get(pose)!;
    control.textContent='…';
    requestAnimationFrame(()=>requestAnimationFrame(()=>{
      try{show(pose);}finally{control.textContent=label;}
    }));
  }));
  add(standing,'Stand');
  add(running,'Stride');
  button('Run',()=>location.assign('?motion'));
  const compareButton=button('Compare',()=>{
    compare=!compare;
    yaw=pitch=0;
    zoom=1;
    resize();
  });
  button('Detail',()=>{zoom=zoom===1?2.62:1;draw()});
  button('Reset',()=>{yaw=pitch=0;zoom=1;draw()});
  show(query.has('stride')?running:standing);
  const limit=(v:number)=>Math.min(.18,Math.max(-.18,v));
  canvas.onpointerdown=e=>canvas.setPointerCapture(e.pointerId);
  canvas.onpointermove=e=>{
    if(!canvas.hasPointerCapture(e.pointerId))return;
    yaw=limit(yaw+e.movementX*.0023);
    pitch=limit(pitch+e.movementY*.0013);
    draw();
  };
  canvas.onwheel=e=>{
    e.preventDefault();
    zoom=Math.min(2.7,Math.max(1,zoom-e.deltaY*.002));
    draw();
  };
  window.onkeydown=e=>{
    if(!['ArrowRight','ArrowLeft'].includes(e.key))return;
    yaw=limit(yaw+(e.key==='ArrowRight'?.05:-.05));
    draw();
  };
  window.addEventListener('resize',resize);
  window.addEventListener('pagehide',e=>{if(!e.persisted)engine.free()});
}
