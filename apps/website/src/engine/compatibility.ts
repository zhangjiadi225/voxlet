import { flatBrush, leftFacing } from './brush';
import { paintLight } from './light';
import { inLantern, voyage } from './voyage';
import { wickOffset } from '../dragon/study/tracks';
import { rhythm } from '../dragon/study/gait';
import { drawExposure } from '../dragon/frames';
import { sideActor, sillClip, type Frame } from '../story/shots';

// Keep the early light pass alive until the GPU actually submits a frame.
// A canvas that acquired a device cannot switch to a 2D context.
export function compatibilityLayer(surface: HTMLCanvasElement) {
  const canvas=document.createElement('canvas');
  canvas.className='live-set';
  canvas.setAttribute('aria-hidden','true');
  surface.after(canvas);
  const ctx=canvas.getContext('2d')!;
  const brush=flatBrush(ctx);
  return (frame?:Frame,sheet?:HTMLImageElement)=>{
    canvas.hidden=!frame;
    if(!frame)return;
    if(canvas.width!==frame.width||canvas.height!==frame.height){
      canvas.width=frame.width;canvas.height=frame.height;
    }
    const actor=sideActor(frame);
    const left=!!frame.flight;
    canvas.classList.toggle('crossing',left);
    canvas.style.clipPath=sillClip(frame);
    ctx.globalAlpha=1;
    const screen=left?leftFacing(brush,frame.width):brush;
    paintLight(screen,frame);
    if(actor&&sheet){
      const {x,feet,scale,exposure}=actor;
      ctx.globalAlpha=1;
      drawExposure(ctx,sheet,left?frame.width-x:x,feet,scale,exposure);
      const [dx,dy]=wickOffset(rhythm(actor.clip,actor.clipTime));
      const wick:[number,number]=[x+(left?-dx:dx)*scale,feet+dy*scale];
      inLantern(screen,frame,wick);
      voyage(screen,frame,wick);
    }
  };
}
