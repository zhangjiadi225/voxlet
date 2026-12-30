import { sculpt } from '../mesh.mjs';
import { mask } from './mask.mjs';
import { pelt } from './pelt.mjs';
import { fan } from './fan.mjs';
import { moth } from './moth.mjs';

const axisX = [1,0,0];

export function fox(scene,pet) {
  const root=sculpt(scene,'',{key:'shore'},pet.at,'jiuwei');
  root.dot([0,0,0],[0,0,1],.004,'ffcf6d');
  root.evolve([[0,undefined,1,pet.yaw],[1,undefined,1,pet.yaw]]);

  // The leap pivots about the planted paws. Preserve the root position
  // at both ends so the host can orbit, rewind and play at any speed.
  const leap=sculpt(scene,'leap',root);
  leap.dot([0,-.235,2.063],[0,0,1],.003,'ffcf6d');
  const motion=(p,y,z,pitch,scale=1)=>[p,[0,y,z],scale,pitch,axisX];
  leap.evolve([
    motion(0,0,0,0),motion(.081,0,0,0,[.994,.99,1.033]),
    motion(.198,.079,0,0,[1.083,1.025,.836]),motion(.239,.082,0,0,[1.086,1.031,.817]),
    motion(.283,.022,.04,-3,[.984,.976,1.019]),motion(.322,-.033,.364,-11,[.962,.99,1.085]),
    motion(.391,-.143,1.308,-13),motion(.46,-.228,1.922,-9),motion(.516,-.291,2.218,-5),
    motion(.559,-.314,2.279,-2),motion(.632,-.299,2.044,1),
    motion(.718,-.234,1.184,4),motion(.817,-.084,.128,3),
    motion(.841,-.052,0,0,[1.031,1,.889]),motion(.862,-.026,0,0,[1.067,1.032,.83]),
    motion(.932,0,0,0,[.986,.99,1.036]),motion(1,0,0,0),
  ]);

  const frame=sculpt(scene,'stance',leap);
  frame.dot([0,-.235,2.063],[0,0,1],.003,'ffcf6d');
  frame.evolve([[0],[.24],[.31,undefined,[1.016,1.02,1.013],1],
    [.45,undefined,[1.11,1.145,1.09],6],[.6,undefined,[1.176,1.227,1.146],10],
    [.69,undefined,[1.18,1.233,1.148],10],[1,undefined,[1.18,1.233,1.148],10]]);
  mask(scene,frame);
  pelt(scene,frame);
  fan(scene,leap);
  moth(scene,frame);
}
