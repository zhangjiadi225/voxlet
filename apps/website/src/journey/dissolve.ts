import { clamp, dark, direction, ease, release, type Frame } from '../story/shots';
import type { Brush } from '../stage/parts';
import { random } from './random';

// The empty room, train and water are still moving underneath. Read the
// colours once at tile resolution, never the full GPU image per frame.
function tiles(harbor:Brush,{width:w,height:h}:Frame){
  const edge=Math.max(4,Math.sqrt(w*h/direction.cells));
  const grid=document.createElement('canvas');
  const cols=grid.width=Math.ceil(w/edge);
  const rows=grid.height=Math.ceil(h/edge);
  const ctx=grid.getContext('2d')!;
  ctx.drawImage(harbor.canvas,0,0,cols,rows);
  const mask=ctx.getImageData(0,0,cols,rows);
  const data=mask.data;
  const dx=w/cols,dy=h/rows;
  const cells=Array.from({length:cols*rows},(_,i)=>{
    const x=(i%cols+.5)/cols,y=(Math.floor(i/cols)+.5)/rows;
    const seed=random(i+343);
    const distance=(1-x)*.79+(1-y)*.21;
    // Lead at the window, then erode the viaduct and finally the sky.
    const curl=.043*Math.sin(y*11+x*6)+.018*Math.sin(y*23-x*8);
    const when=clamp(distance+curl+.086*(seed-.5),0,1);
    const at=release+when*(dark-release-570);
    const color=data[4*i]*65536+data[4*i+1]*256+data[4*i+2];
    return {x:x*w,y:y*h,at,color,life:315+250*random(i+718),
      vx:edge*(2+14*seed),vy:edge*(-9+14*random(i+21)),spin:seed*4-2};
  });
  // Collect the narrow strip of moving pieces in the mask traversal.
  // Reuse its storage when seeking, without retaining an old clock.
  const moving=new Uint32Array(cells.length);
  return (c:Brush,f:Frame)=>{
    const now=f.ms;
    let length=0;
    for(let i=0;i<cells.length;i++){
      const age=now-cells[i].at;
      data[i*4+3]=age<0?255:age>112?0:255*(1-ease(0,112,age));
      if(age>0&&age<cells[i].life)moving[length++]=i;
    }
    ctx.putImageData(mask,0,0);
    c.save();
    c.globalCompositeOperation='destination-in';
    c.imageSmoothingEnabled=false;
    c.drawImage(grid,0,0,w,h);
    c.restore();
    // Debris lives behind the running rig in the same depth-tested batch.
    f.fragments=batch=>{
      for(let i=0;i<length;i++){
        const p=cells[moving[i]];
        const k=(now-p.at)/p.life;
        const t=k*k*direction.drift;
        const x=p.x+p.vx*t,y=p.y+p.vy*t+edge*5*t*k;
        const alpha=ease(0,.15,k)*(1-ease(.42,1,k));
        const d=1-.93*k*k;
        batch.rect(x,y,dx*d,dy*d,{color:p.color,alpha,rotation:p.spin*t,depth:.995});
        if(p.spin>1.66){
          const s=edge*(.14+.22*k);
          batch.rect(x+dx*.38,y-dy*.31,s,s,{color:p.color>0x822000?0xffd88c:0x98bffe,
            alpha:alpha*.68,rotation:t*4,depth:.994});
        }
      }
    };
  };
}

export function dissolve(){
  let draw:ReturnType<typeof tiles>|undefined;
  let width=0,height=0;
  return (ctx:Brush,f:Frame)=>{
    if(f.ms<release||f.ms>=dark){draw=undefined;return}
    if(!draw||width!==f.width||height!==f.height){
      width=f.width;height=f.height;
      draw=tiles(ctx,f);
    }
    draw(ctx,f);
  };
}
