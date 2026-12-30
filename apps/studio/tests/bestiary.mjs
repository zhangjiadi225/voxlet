import assert from 'node:assert/strict';
import { test } from 'node:test';
import { spirits, perches, perch, placement, portrait } from '../src/registries/featured/bestiary.ts';
import { onBank, qingqiuCamera, plumeStart } from '../src/registries/featured/qingqiu.ts';
import { framing } from '../src/playback/framing.ts';
import { MOTION_IDS } from '../src/registries/particleMotions.ts';
import { disperse, groupPose, processionTime, spiritAt } from '../src/features/playground/direction/metamorphosis.ts';

test('both ages land on their assigned perch and can be picked after a turn',()=>{
  assert.equal(new Set(spirits.map(s=>s.id)).size,10);
  for(const s of spirits) {
    const [u,v,d]=perches[s.id];
    for(const age of ['cub','guardian']){
      const [l,,r,b]=s[age];
      const {scale,position}=perch(s,age);
      const foot=onBank((l+r)/2,b);
      const at=onBank(u,v,d);
      assert.ok(foot.every((n,i)=>Math.abs(n*scale+position[i]-at[i])<1e-4));
      const box=placement(s,age);
      const lens=portrait(s,age);
      assert.ok(box.height/10<lens.ortho_height_voxels && box.width/10<lens.ortho_height_voxels*16/9);
    }
    for(const yaw_rad of [-.16,0,.16]){
      const camera={...qingqiuCamera,yaw_rad};
      const [x,y]=framing(camera).project(onBank(u,v-84,d));
      assert.equal(spiritAt(camera,x,y)?.id,s.id);
    }
  }
});

test('all eight native particle motions release both at rest and after a reverse',()=>{
  assert.deepEqual(new Set(spirits.map(s=>s.motion)),new Set(MOTION_IDS));
  for(const motion of MOTION_IDS){
    const packets=[],engine={sendPacket:p=>packets.push(p)};
    for(const q of [0,.23,.67,1,.57,.31,0]){
      disperse(engine,'cub',motion,q);
      const [coat,grain]=packets.splice(0);
      assert.equal(grain.motion,motion);
      assert.equal(grain.cmd,'setActorParticles');
      assert.ok(coat.value>=0 && coat.value<=1);
      if(q===0 || q===1){
        assert.equal(coat.value,1-q);
        assert.equal(grain.progress,0);
      } else assert.ok(grain.progress>0 && grain.progress<1);
    }
  }
});

test('the procession ends at a stable adult pose and reversing restores all cubs',()=>{
  assert.equal(new Set(plumeStart).size,9);
  assert.ok(Math.max(...plumeStart)+.323<=1);
  for(const [i,s] of spirits.entries()){
    const last=new Map();
    const engine={sendPacket:p=>last.set(p.actor_id+':'+(p.name??p.motion),p.value??p.progress)};
    for(const t of [0,16,0]){
      const f=processionTime(t,i);
      assert.equal(f,Number(t===16));
      groupPose(engine,s,f);
      assert.equal(last.get(s.id+'_cub:presence'),1-f);
      assert.equal(last.get(s.id+'_cub:'+s.motion),0);
      assert.equal(last.get(s.id+'_guardian:presence'),f);
      assert.equal(last.get(s.id+'_guardian:unfurl'),f);
    }
  }
});
