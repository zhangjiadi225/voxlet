import { tau, tint, trs } from '../surface.mjs';
import { onBank } from '../../../../src/registries/featured/qingqiu.ts';

export const across = [0,1,0];
export const beat = (time, at, width) => Math.exp(-(((time-at)/width)**2));

// Paint each eyelid on the actual skull surface. The iris and upper lash
// move onto it as a single stepped cluster, leaving a curved closed line.
export function gaze(rig, head, anchor, eyes, times) {
  const base=onBank(...anchor);
  const lids=eyes.map(([x,y,w,h,slope,coat],i)=>{
    const at=[x,y,anchor[2]];
    const lid=rig.bone('eye_'+i,head.key,at);
    const delta=onBank(...at).map((n,k)=>n-base[k]);
    if(times) lid.animate(160,q=>{
      const t=q*8;
      const closed=Math.max(...times.map(at=>beat(t,at,.062)));
      return trs([0,-.04,-.06*closed],[1,1,1-.962*closed]);
    });
    return {x,y,w,h,slope,coat,lid,delta};
  });
  return (u,v,p,color,size,detail)=>{
    if(times && !detail) return false;
    for(const {x,y,w,h,slope,coat,lid,delta} of lids) {
      const dx=(u-x)/w, dy=(v-y-slope*(u-x))/h;
      if(dx*dx+dy*dy>1) continue;
      const local=p.map((n,k)=>n-delta[k]);
      // Coarse samples on the lake need the same relative clearance as
      // portrait samples. Offset along the view ray to keep the iris centred.
      // The deforming iris travels across the stepped relief. Overlap
      // adjacent samples to seal the gaps exposed by a side view.
      const width=times ? size : size*1.22;
      const lift=size*1.7;
      const rise=onBank(887,764,-lift)[2];
      if(detail) lid.dot([local[0],local[1]-lift,local[2]+rise],[0,-1,0],width,color);
      const crease=dy-.21+dx*dx*.33;
      // The upper lid catches a narrow highlight. The lower lid falls
      // into the lash shadow before meeting the cheek.
      const fur=times ? coat : tint(coat(dx,dy),1-.038*dx*dx+
        .052*beat(crease,-.26,.14)-.126*beat(crease,.17,.24));
      head.dot(p,[0,-1,0],width,Math.abs(crease)<.102?'361932':fur);
      return true;
    }
    return false;
  };
}

export function flame(rig, warm) {
  const name='flame';
  const [x,y]=warm?[568,705]:[503,553];
  const fire=rig.bone(name,'root',[x,y,-6]);
  const border=warm?[533,643,561,632,593,629,602,709,588,732,548,737,533,716]:
    [465,459,537,460,541,590,466,588];
  rig.coat(name,border,-6,1.84,{fire:true,step:1});
  fire.animate(96,q=>{
    const a=tau*q;
    const touch=beat(q,.227,.058)+beat(q,.731,.063);
    const drift=warm?Math.sin(a*2):Math.sin(a*3);
    return trs([.52*drift,0,.85*Math.sin(a*4)-(warm?0:1.22*touch)],
      [1+.09*drift,1,1+.115*Math.sin(a*9)],6*Math.sin(a*3),across);
  });
}

// Blend distal motion into the parent at the base of a brush or feather.
export function blend(scene,bone,anchor,start,end,kind='blend') {
  const origin=onBank(...anchor);
  const local=point=>onBank(...point).map((v,i)=>v-origin[i]);
  scene.source.representations.solid.nodes[bone.key].binding={
    kind,start:local(start),end:local(end),
  };
}
