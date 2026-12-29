import { clamp, ease, mix, seedAt, worldAt, landing, type Frame } from '../story/shots';
import { random } from '../journey/random';
import { halo } from './beacon';
import type { LightBrush } from './brush';

// Project the painted cells as a relief around the ember. Orthographic
// yaw keeps both the front and side of each cell rectangular, so they
// fit in the same depth-ordered effects submission as the native core.
export function seed(batch:LightBrush,f:Frame){
  const {drawing,ms,width:w,height:h}=f;
  if(!drawing||ms<seedAt||ms>=landing)return;
  const x=w*.5,y=h*.5,unit=Math.min(w,h);
  const age=ms-seedAt;
  const pulse=ease(0,125,age)*(1-ease(690,1360,age));
  const form=ease(136,519,age);
  const wave=clamp((ms-worldAt)/(landing-worldAt));
  const collapse=ease(733,1210,age);
  const diameter=unit*mix(.009,.126,form)*(1-.95*collapse);
  const color=drawing.tint;
  if(pulse){
    halo(batch,x,y,diameter*.93+unit*.042,color,pulse*.69);
    const bead=unit*.012*(1-form);
    batch.rect(x,y,bead,bead,{color:0xfff9dc,alpha:pulse});
    const yaw=1.07-.97*ease(170,730,age)-.65*collapse;
    const c=Math.cos(yaw),s=Math.sin(yaw);
    const side=diameter/9;
    const depth=side*(.72+.6*(1-form));
    const pts=drawing.points;
    // Traverse from far to near, switching order when the other side
    // turns into view. Holes and off-centre drawings stay intact.
    for(let i=0;i<pts.length;i++){
      const p=pts[s<0?pts.length-1-i:i];
      const u=x+p.x*side*c,v=y+p.y*side;
      const visible=pulse*ease(.01,.35,form);
      const shade=((p.color>>1)&0x7f7f7f);
      batch.rect(u+Math.sign(s)*side*c*.5,v,depth*Math.abs(s),side,
        {color:shade,alpha:visible});
      batch.rect(u-s*depth*.5,v,side*c*1.01,side,{color:p.color,alpha:visible});
      batch.rect(u-s*depth*.5,v-side*.449,side*c,side*.1,{color:0xfffbd8,alpha:visible*.45});
    }
  }
  if(!wave||!f.road)return;
  // A little of the seed runs ahead of her, picking out the entry
  // edge and the stone where the downstroke of the jump will finish.
  const road=f.road;
  const approach=ease(-1200,-985,road.age)*(1-ease(-985,-612,road.age));
  halo(batch,0,h*(f.portrait?.27:.30),unit*.18,color,.46*approach);
  const drop=ease(-1130,-502,road.age);
  const floor=road.origin+road.step*.16*road.scale;
  const focus=1-ease(-390,0,road.age);
  for(let i=0;i<19&&focus;i++){
    const k=clamp(drop*1.22-.012*i);
    if(!k)continue;
    const d=unit*.005*(1-i/20);
    const u=mix(x,floor,k)+Math.sin(k*Math.PI)*unit*(.107+.035*random(i));
    const v=mix(y,road.ground,k);
    batch.rect(u,v,d,d,{color:i%3?color:0xffefba,alpha:focus*(1-i/19),depth:.97});
  }
  halo(batch,floor,road.ground,road.scale*9,color,.55*drop*focus);

  const distance=Math.hypot(w,h)*.66*(1-(1-wave)**2);
  const strength=Math.sin(Math.PI*wave);
  for(let i=0;i<324;i++){
    const a=2.4*i;
    const r=distance*(.58+.42*random(i+57));
    const d=unit*(.0014+.003*random(i+177)**3);
    batch.rect(x+r*Math.cos(a),y+r*Math.sin(a)*.78,d,d,
      {color:i%4?color:0xfff3c2,alpha:strength*(.21+.64*random(i+73)),rotation:a,depth:.99});
  }
}
