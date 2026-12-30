// A cage section is [height, half width, nose, nape, optional centre X].
// Adjacent sections keep the same numbered seam, so the mesh can be
// resampled into named points with an exact second shape at every address.
import { createHash } from 'node:crypto';
import { bead, sweep, trs, tau } from '../../surface.mjs';

export const sides = [-1,1], ivory='ffedcd', ink='321a28', brass='ef9c25', jade='0cb09d';
const round = v=>Math.round(v*10000)/10000;
const diff = (a,b)=>a.map((v,i)=>v-b[i]);
const cross = ([a,b,c],[x,y,z])=>[b*z-c*y,c*x-a*z,a*y-b*x];
const unit = p=>p.map(v=>v/(Math.hypot(...p)||1));
const plane = [[0,0],[.39,.027],[.76,.135],[.958,.306],[1,.504],[.875,.796],[.56,.95],[0,1]];
const section = plane.concat(plane.slice(1,-1).reverse().map(([x,y])=>[-x,y]));
function spline(a,b,c,d,t){
  return b.map((v,k)=>v+.5*t*(c[k]-a[k]+t*(2*a[k]-5*v+4*c[k]-d[k]+t*(3*(v-c[k])+d[k]-a[k]))));
}
function mesh(cage,horizontal) {
  const last=cage.length-1;
  const rings=cage.map(([h,w,front,rear,mid=0])=>section.map(([u,v])=>{
    const x=mid+u*w, y=front+(rear-front)*v;
    return horizontal ? [x,h,y] : [x,y,h];
  }));
  return (index,t,edge,u)=>{
    const at=k=>{
      const i=(edge+section.length+k)%section.length;
      return spline(rings[Math.max(0,index-1)][i],rings[index][i],rings[index+1][i],rings[Math.min(last,index+2)][i],t);
    };
    return spline(at(-1),at(0),at(1),at(2),u);
  };
}
export function carve(joint, rows, pigment, step=.049, adult, horizontal=false) {
  const base=mesh(rows,horizontal), grown=adult && mesh(adult,horizontal);
  const start=joint.motions?.length ?? 0;
  for(let i=0;i<rows.length-1;i++) {
    const distance=(sample)=> Math.max(...[0,2,4,7].map(k=>Math.hypot(...diff(sample(i,0,k,0),sample(i,1,k,0)))));
    const count=Math.ceil(Math.max(distance(base),grown ? distance(grown)*.72 : 0)/step*1.15);
    for(let k=0;k<section.length;k++) {
      const width=(sample)=> Math.max(...[0,.5,1].map(t=>Math.hypot(...diff(sample(i,t,k,0),sample(i,t,k,1)))));
      const cols=Math.ceil(Math.max(width(base), grown ? width(grown)*.72:0)/step*1.1);
      for(let a=0;a<count;a++)for(let b=0;b<cols;b++){
        const t=(a+.5)/count,u=(b+.25+.5*(a%2))/cols;
        const p=base(i,t,k,u);
        const across=diff(base(i,t,k,u+.01),base(i,t,k,u-.01));
        const along=diff(base(i,t+.01,k,u),base(i,t-.01,k,u));
        const normal=unit(horizontal ? cross(along,across) : cross(across,along));
        const color=typeof pigment==='function' ? pigment(p,(i+t)/(rows.length-1)) : pigment;
        joint.dot(p,normal,step*(adult?.98:.86),color);
        if (grown) {
          const delta=diff(grown(i,t,k,u),p).map(round);
          joint.motions.push(delta);
        }
      }
    }
  }
  if(grown && joint.motions.length>start) joint.bind();
}

export function animal(scene,pet) {
  const id=pet.id;
  const base=scene.joint(id+'_play','shore',pet.at);
  bead(base,[0,0,.043],.009,'d3b672');
  const root=scene.joint(id,base.key);
  const child=(name,parent,at)=>{
    const j=scene.joint(id+'_'+name,parent.key,at);
    j.motions=[];
    j.bind=()=>{
      const solid=scene.source.representations.solid, target=j.key+'_grown';
      solid.morph_targets ??= {};
      const revision=createHash('sha256').update(JSON.stringify(solid.nodes[j.key].patches.skin)).digest('hex').slice(0,16);
      solid.morph_targets[target]={ part:j.key,base_geometry_revision:revision,deltas:j.motions.map((pos_delta,i)=>({
        address:{kind:'named',patch:'skin',point_id:'v'+i},pos_delta,
      }))};
      scene.source.drivers[target]={ rep:'solid',scope:'actor_pose',input:{kind:'param',param:id},
        target:{kind:'morph_weight',part:j.key,target},
        samples:[[0,0],[.24,0],[.73,1],[1,1]].map(([input,value])=>({input,value:{kind:'scalar',value}})) };
    };
    return j;
  };
  const grow=(j,end,init=trs(),at=.24,until=.73)=>j.drive(id,[[0,init],[at,init],[until,end],[1,end]]);
  const reveal=(j,at=.52,until=.96)=>grow(j,trs(),trs([0,0,0],.007),at,until);
  return { base,root,child,grow,reveal };
}

// Almond eye set into a curved mask. Gold or blue reflected light catches
// the lower lid. The two pin lights ride the animated lid during a blink.
export function eyes(rig,head,x,y,z,r,hue,seed) {
  const lid=rig.child('lids',head,[0,0,z]);
  lid.animate(160,t=>{
    const f=(t*8+seed)%8;
    const w=Math.min(1,Math.min(Math.abs(f-1.43),Math.abs(f-4.94))/.089);
    return trs([0,0,0],[1,1,.085+.915*w]);
  });
  for (const s of sides) {
    const dx=x*s;
    const rows=[[-1,.06,.06],[ -.87,.56,.36],[-.47,.86,.62],[.19,.93,.66],[.68,.79,.46],[.955,.482,.19],[1,.14,.04]];
    carve(lid,rows.map(([a,b,d])=>[a*r,b*r,y-d*r,y+r*.45,dx+s*a*r*.11]),
      ([u,v,w])=>w<-.46*r && Math.abs(u-dx)<r*.68 ? hue : '21142d',.022);
    bead(lid,[dx-r*.305,y-r*.617,.378*r],.29*r,'fffdf1',.58);
    bead(lid,[dx+r*.29,y-r*.631,-.38*r],.113*r,'fff0dc',.48);
  }
}

export function grin(head,y,z,r) {
  carve(head,[[z-r,.01,y-.011,y+.011],[z-.12*r,r,y-r*.7,y+r*.5],[z+.5*r,r*.84,y-r*.39,y+.043],[z+.58*r,.03,y,y+.05]],ink,.019);
  for (const s of sides) sweep(head,[[0,y-.014,z-r*.84,.021],[s*r*.79,y-.008,z-r*1.51,.026],
    [s*r*1.72,y+.035,z-r*1.26,.018],[s*r*2.01,y+.054,z-.87*r,.008]],ink,.02);
}

export function amulet(rig,parent,at,gem=jade) {
  const jewel=rig.child('pendant',parent,at);
  jewel.animate(96,t=>trs([0,0,0],[1,1,1],9*Math.cos(tau*t*7),[0,1,0]));
  sweep(jewel,[[0,0,0,.041],[0,0,-.17,.041]],brass,.03);
  bead(jewel,[0,0,-.247],.196,'e48d30',.17);
  bead(jewel,[0,-.087,-.241],.127,gem,.33);
  bead(jewel,[-.04,-.198,-.201],.032,'fffec4',.72);
}
