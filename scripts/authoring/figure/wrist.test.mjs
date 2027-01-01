import assert from 'node:assert/strict';
import { test } from 'node:test';
import { branches } from '../../../skills/voxlet-craft/scripts/figure/solid/branches.mjs';
import { armStations } from '../../../skills/voxlet-craft/scripts/figure/solid/limbs.mjs';
import { dampWrist, wristPlans } from '../../../skills/voxlet-craft/scripts/figure/solid/wrist.mjs';
import { skinRoles } from '../../../skills/voxlet-craft/scripts/figure/solid/glb.mjs';

const box = { high:1, height:1, center_x:0, center_y:0 };
const cloud = points => ({ points, byId:new Map(points.map(p => [p.id, p])) });

function joints(sign = 1) {
  const nodes = [[1,2,3,4,5],[],[6],[7],[],[],[8,9],[10,11],[],[],[],[]].map(children => ({ children }));
  const gltf = { nodes, skins:[{ joints:nodes.map((_,i) => i) }] };
  const points = [];
  function patch(joint, x, z, count = 8) {
    for (let i=0; i<count; i++) {
      const id = points.length;
      points.push({ id, joint, part:'body', radius:.008, normal:[0,0,z===0 ? -1 : 1],
        pos:[sign*(x+(i%2-.5)*.01), i*.002, z], triangle:{ positions:0, vertices:[3*id,3*id+1,3*id+2] } });
    }
  }
  patch(1,0,1,24);
  for (const i of [0,1]) {
    const s = i ? -1 : 1;
    patch(2+i,s*.16,.52);
    patch(4+i,s*.07,0);
    patch(8+2*i,s*.24,.45);
    patch(9+2*i,s*.27,.43);
  }
  return { points, gltf };
}

test('bilateral source trees include unweighted wrists and digits, reject a single foot or ambiguous links', () => {
  for (const sign of [-1,1]) {
    const { points, gltf } = joints(sign);
    const r = branches(points,gltf,box);
    assert.deepEqual([r.arms.length,r.feet.length,r.roots.get(11),r.grips.get(11)], [2,2,3,7]);
    assert.equal(branches(points.filter(p => p.joint !== 4),gltf,box).feet.length,0);
    assert.equal(branches(points.map(({ joint,...p }) => p),gltf,box).arms.length,0);
    const shin = points.map(p => p.joint === 4 && p.id % 2 ? { ...p, pos:[.07,0,.24] } : p);
    assert.equal(branches(shin,gltf,box).feet.length,0);
    gltf.nodes[1].children = [7];
    assert.equal(branches(points,gltf,box).labels.size,0);
    gltf.nodes[1].children = [0];
    assert.equal(branches(points,gltf,box).labels.size,0);
  }
});

test('mixing finger weights can still determine a whole branch, mixing sides cannot', () => {
  const { points, gltf } = joints();
  const roles = branches(points,gltf,box);
  Object.assign(gltf.nodes[0], { mesh:0, skin:0 });
  gltf.meshes = [{ primitives:[{ attributes:{ JOINTS_0:0, WEIGHTS_0:1 } }] }];
  gltf.bufferViews = [0,12].map(byteOffset => ({ buffer:0, byteOffset, byteLength:12 }));
  gltf.accessors = [0,1].map(bufferView => ({ bufferView, count:3, type:'VEC4', componentType:5121 }));
  const bin = Buffer.alloc(24);
  const vote = second => {
    for (const i of [0,4,8]) {
      bin[i] = 8;
      bin[i+1] = second;
      bin[i+12] = bin[i+13] = 127;
    }
    return skinRoles({ gltf, bin },0,roles)('n0_m0_p0_t0_a');
  };
  assert.deepEqual(vote(9),{ skin:'arm', joint:undefined, armRoot:2, grip:6 });
  assert.deepEqual(vote(11),{ skin:'arm', joint:undefined, armRoot:undefined, grip:undefined });
});

test('only a fully isolated branch translates and the draft must remain separated', () => {
  const { points, gltf } = joints();
  const r = branches(points,gltf,box);
  for (const p of points) Object.assign(p,{ skin:r.labels.get(p.joint), armRoot:r.roots.get(p.joint) });
  const arms = points.filter(p => p.skin === 'arm');
  const data = cloud(points);
  const proposals = () => wristPlans(data,arms,data,box,.8);
  const plans = proposals();
  assert.deepEqual(plans.map(g => g.params.count),[24,24]);
  assert.equal(plans[0].verify(data).safe,true);
  const trial = cloud(points);
  trial.byId.set(0,{ ...points[0], pos:arms[0].pos });
  assert.equal(plans[0].verify(trial).safe,false);
  points[0].triangle.vertices[0] = points.at(-1).triangle.vertices[0];
  assert.equal(proposals().length,1);
  points[0].pos = arms[0].pos;
  assert.equal(proposals().length,0);
});

test('a hand correction cannot tear an indexed joint or slide through its neighbours', () => {
  const hand = [0,1,2].map(i => ({ id:'h'+i, part:'p', pos:[i*.05,0,.5], radius:.01,
    grip:0, triangle:{ positions:0, vertices:[i] } }));
  const rest = hand.map(({ grip,...p },i) => ({ ...p, id:'r'+i, pos:[i*.05,0,.49] }));
  const data = cloud([...hand,...rest]);
  const [plan] = wristPlans(data,data.points,data,box,1.2);
  assert.equal(plan.verify(data).safe,true);
  const slide = cloud([...hand,...rest.map(p => ({ ...p, pos:[p.pos[0]+.05,0,.49] }))]);
  const audit = plan.verify(slide);
  assert.ok(audit.shared_gap > .01 && audit.extra_added > 0 && audit.extra_opened > 0);
  assert.equal(audit.safe,false);
});

test('a failed wrist moves partway from the same bounded field, an isolated collision stays rejected', () => {
  const source = { params:{ scale:1, offset:[.1,-.1,0] } };
  const over = { safe:false, contacts:50, shared_gap:.02, extra_opened:4, extra_added:3 };
  const damped = dampWrist(source,over);
  assert.equal(damped.params.strength,.4);
  assert.equal(dampWrist(source,{ safe:true }),source);
  assert.equal(dampWrist(source,{ ...over, contacts:0 }),null);
  const base = [{ id:'upper',at:0,to:0,scale:[.75,.9] },
    { id:'lower',at:1,scale:[1,1],rigid_from_previous:true }];
  const next = armStations(damped.params,base);
  assert.ok(next[1].to > next[0].to);
  assert.equal(next[1].to,.96);
  assert.equal(next[0].width[1],.85);
  assert.equal(next[1].rigid_from_previous,undefined);
  assert.equal(base[0].scale[0],.75);
});
