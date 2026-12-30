import { createHash } from 'node:crypto';
import { onBank } from '../../../../src/registries/featured/qingqiu.ts';
import { tau, trs } from '../surface.mjs';
import { across, beat, blend, gaze } from './acting.mjs';

// The clip supplies a default performance. A host can hold or release one
// channel without taking over the clock or copying any of the point data.
function channel({source},name,keys) {
  source.params[name]={kind:'scalar',min:0,max:1,default_value:0,allow_host:!!keys};
  if(keys) (source.actions.idle.param_tracks??={})[name]=keys;
}

const round=v=>Math.round(v*10000)/10000;

// Resolve the painted region once in bind space. x and y are registration
// pixels relative to this joint, depth is in scene units. All depth samples
// on the same fibre receive the same displacement, even when viewed obliquely.
function deform({source},part,param,offset) {
  const solid=source.representations.solid;
  const {points}=solid.nodes[part].patches.skin.shape;
  const target=part+'_'+param;
  const deltas=[];
  for (const [point_id,{pos,radius}] of Object.entries(points)) {
    const x=pos[0]*10,y=-10*(pos[2]*Math.cos(.115)+pos[1]*Math.sin(.115));
    const shift=offset(x,y,radius);
    if(!shift) continue;
    const [dx,dy,d]=shift;
    const delta=onBank(887+dx,764+dy,d);
    if(Math.hypot(...delta)<.025) continue;
    deltas.push({address:{kind:'named',patch:'skin',point_id},pos_delta:delta.map(v=>Math.round(v*100)/100)});
  }
  if(!deltas.length) throw Error('Empty fox deformation: '+target);
  const revision=createHash('sha256').update(JSON.stringify(points)).digest('hex').slice(0,16);
  (solid.morph_targets??={})[target]={part,base_geometry_revision:revision,deltas};
  source.drivers[target]={rep:'solid',scope:'actor_pose',input:{kind:'param',param},
    target:{kind:'morph_weight',part,target},
    samples:[0,1].map(input=>({input,value:{kind:'scalar',value:input}}))};
}

export function eyes(scene,rig,head,anchor,regions,times) {
  const paint=gaze(rig,head,anchor,regions);
  const keys=[{ms:0,value:0}];
  for(const t of times) {
    for(const [ms,value] of [[-100,0],[-49,.32],[-12,1],[23,1],[69,.41],[151,0]]) {
      keys.push({ms:t+ms,value});
    }
  }
  keys.push({ms:8000,value:0});
  channel(scene,'blink',keys);
  // After the face has been carved, pull each iris into its own curved
  // lash, then tuck it behind the lid. The far eye has a different slope.
  function close() {
    regions.forEach(([, ,w,h,slope],i)=>{
      deform(scene,'eye_'+i,'blink',(x,y,r)=>[0,slope*x+h*(.21-.33*(x/w)**2)-y,r*4.1]);
    });
  }
  return {paint,close};
}

export function breathe(scene,adult) {
  const keys=Array.from({length:81},(_,i)=>{
    const a=tau*i/80;
    return {ms:i*100,value:round(.5-.5*Math.cos(a*(adult?2:3)-.37*Math.sin(a*2)))};
  });
  channel(scene,'breath',keys);
  if(adult) {
    // Free ends below the collar, with the bell and both feet outside the falloff.
    deform(scene,'shoulders','breath',(x,y)=>{
      const w=beat(x,-169,60)*beat(y,184,36);
      return [-3.8*w,7.6*w,-.94*w];
    });
  } else {
    deform(scene,'bib','breath',(x,y)=>{
      const w=beat(x,13,21)*beat(y,-29,15);
      return [.095*(x-14)*w,3.65*w,-.56*w];
    });
  }
}

// Bake the contact from the two moving anchors. The pad yields while the
// flame folds away. Moving the arm or retiming the drift regenerates both.
export function touch(scene) {
  channel(scene,'touch');
  scene.source.actions.idle.motion_links={solid:[{
    kind:'contact',source:{part:'pad',offset:[1.39,-.7,.35]},
    target:'flame',radius:1.88,falloff:1.45,param:'touch',
  }]};
  deform(scene,'wrist','touch',(x,y)=>{
    const w=beat(x,27,16)*beat(y,-24,13);
    return [.17*(x-25)*w,4.4*w,.33*w];
  });
  deform(scene,'flame','touch',(x,y)=>{
    const w=beat(x,-10,15)*beat(y,21,17);
    return [6.4*w,-7.7*w,-.18*w];
  });
}

// Keep a single continuous surface per brush. The tip socket follows
// the final joint, so the host spark follows the fully curled edge.
export function brush(scene,rig,base,bend,tip,outline,id,adult) {
  const stem=rig.socket((adult?'fan_':'tail_')+id,'root',base);
  const mid=rig.socket('wave_'+id,stem.key,bend);
  const along=t=>base.map((n,i)=>n+t*(tip[i]-n));
  const pivot=along(.73);
  const end=rig.bone('curl_'+id,mid.key,pivot);
  rig.socket('tip_'+id,end.key,tip);
  // The guardian's low left brush emerges from behind the whole skull.
  // Start its bend under the ear so both ramps have painted samples.
  const hidden=adult && id===2;
  blend(scene,end,pivot,along(hidden ? .42 : .1),along(.96),'chain');
  rig.coat(end.key,outline,[base,bend,tip],adult?(hidden?4.5:7.4):3.78,{step:adult?2:1});
  const delay=id*(adult ? .012:.018);
  // The last tips are still recovering at the loop seam.
  const echo=(q,t,width)=>beat(q-t-Math.round(q-t),0,width);
  const lift=q=>echo(q,.236+delay,.061)+.72*echo(q,.743+delay,.064);
  const side=tip[0]<base[0]?1:-1;
  const swing=q=>Math.sin(tau*2*(q-delay)-.26*id);
  stem.animate(96,q=>trs(undefined,1,(adult ? .91:2.35)*swing(q)+side*(adult ? .58:3.3)*lift(q),across));
  mid.animate(112,q=>trs([0,(adult?1.1:.28)*Math.sin(q*tau-id*.45),0],1,
    (adult?3.52:5.6)*swing(q-.049)+side*(adult?1.52:4.4)*lift(q-.033),across));
  end.animate(128,q=>trs(undefined,1,(adult?5.4:8.5)*swing(q-.093)+
    1.85*Math.sin(3*tau*q-id*.76)+side*(adult?3.5:6)*lift(q-.064),across));
  return stem;
}
