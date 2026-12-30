import { tau, trs, tint } from '../surface.mjs';
import { trafficAt } from '../../../../src/registries/featured/nightport.ts';
const iron='13233c', coal='050d1a', sky='72f5ff', coral='fa4d29', gold='ffb23c';
const seed=i=>{const q=Math.sin(223.6*i)*7563;return q-Math.floor(q);};
const normals=[0,-1,0];
function disc(joint,r0,r1,paint,ticks=1) {
  const n=Math.ceil(tau*r1/.153);
  for(let i=0;i<n;i++){
    const a=tau*i/n;
    if(i*ticks/n%1>.54 && ticks>1)continue;
    for(let r=r0;r<r1;r+=.14){
      const ledge=1+.42*Math.sin(a)+.14*Math.sin(a*3)+.19*(seed(i*23+r)-.5);
      const sheen=r>r1-.2?1.67:ledge;
      joint.dot([Math.cos(a)*r,-r0*.035,Math.sin(a)*r],normals,.137,tint(paint,sheen));
    }
  }
}

// Brake pins and drums have an independent stroke from the street. Both
// ropes wind up 27 m while the counterweights fall through the side slots.
export function winch(scene,art){
  const base=scene.joint('machinery');
  for(const side of [-1,1]){
    const x=side*40.8;
    const axle=scene.joint(side<0?'west':'east',base.key,[side===-1?-36.7:x,-10,79.5]);
    const hot=side<0?gold:sky;
    disc(axle,.1,5.38,coal);
    disc(axle,4.6,5.6,'b87838',36);
    disc(axle,3.6,4.85,'796346');
    disc(axle,3.5,3.85,hot);
    disc(axle,1.2,3.68,'545163',9);
    disc(axle,1.08,1.6,hot);
    disc(axle,.68,.93,'ffefbd',6);
    // Raised ribs and twin rings of catches sit in front of the brake.
    for(let i=0;i<24;i++){
      const a=tau*i/24;
      for(const r of [1.24,4.24]) {
        const c=Math.cos(a)*r,z=Math.sin(a)*r;
        axle.dot([c,-.38,z],normals,.172,coal);
        axle.dot([c,-.43,z+.03],normals,.107,i%3===1?'fff6bf':'ac936d');
      }
    }
    axle.drive('lift',Array.from({length:17},(_,i)=>[i/16,trs([0,0,0],1,side*i*33,[0,1,0])]));
    // A clevis enters from the outside and retracts before the lift.
    for(const z of [32.7,59.7]) {
      base.box([x+side*3,-16.4,z],[3.37,6.4,3.4],iron,.314);
      base.box([x+side*3,-19.63,z],[2.41,.25,1.87],coal,.223);
      const pin=scene.joint('bolt_'+side+'_'+Math.round(z),base.key,[x,-19.4,z]);
      pin.box([0,0,0],[5,1,1.32],'897467',.243);
      pin.box([-2*side,0,0],[.56,1.12,1.47],gold,.198);
      for(let k=0;k<5;k++){
        pin.box([k*.65-1.39,-.51,0],[.18,.03,1.22],k===2?coal:'48363a',.08);
      }
      for(const corner of [-1,1]){
        base.box([x+side*3+corner,-19.77,z+.71],[.22,.16,.21],gold,.13);
        base.box([x+side*3+corner,-19.77,z-.71],[.22,.16,.21],gold,.13);
      }
      pin.drive('unlock',[[0,trs()],[1,trs([side*4.26,0,0])]]);
    }
    for(const offset of [-1,1]) {
      const suspension=scene.joint('line_'+side+'_'+offset,base.key,[x-side*3.37+offset*.24,-12,79]);
      suspension.box([0,0,-21.5],[.24,.36,43],offset>0?coal:'b39972',.19);
      suspension.drive('lift',[[0,trs()],[1,trs([0,0,0],[1,1,16/43])]]);
    }
    const weight=scene.joint('weight_'+side,base.key,[x+side*4.68,-8.3,65]);
    weight.box([0,0,0],[2.24,1.9,10],iron,.21);
    for(const z of [-4.4,-3,2.6,3.9])weight.box([0,-1,z],[2.25,.2,.54],hot,.176);
    weight.drive('lift',[[0,trs()],[1,trs([0,0,-27])]]);
    for(const j of [-1,1]){
      base.box([x+side*4.68+j*.84,-6,56],[.18,.18,48],coal,.16);
    }
  }
  // Underpass on each side of the noodle counter. Work lights, chipped
  // caution bars and fins catch the moving rain as the courier passes.
  base.box([-13.5,-28,8.1],[3.6,9.7,16.4],coal,.238);
  base.box([-13.5,-39,0],[4,20,.16],iron,.175);
  // Vent grille inside the short recess between the shutter and the lift.
  for(let i=0;i<28;i++){
    base.box([-13.49,-33.1,.66+i*.53],[3.44,.33,.24],i%5===3?'423748':'1b273c',.17);
  }
  for(const x of [-14.86,-12.3]){
    base.box([x,-33.21,7.71],[.21,.38,15.42],'625250',.114);
    base.box([x,-33.43,10.11],[.13,.09,3.71],sky,.083);
  }
  for(const x of [-71,-7]){
    base.box([x,-39.1,6.1],[10.4,2,13],coal,.323);
    base.box([x,-39.1,12.7],[10.82,2.6,.18],'655b5f',.311);
    base.box([x,-40.36,12.5],[10.35,.15,.21],sky,.22);
    for(let i=0;i<13;i++)base.box([x,-40.16,1+i*.69],[8.8,.18,.31],iron,.221);
    for(const k of [-4.81,4.81]){
      for(let i=0;i<8;i++)base.box([x+k,-40.24,1.4+i*1.38],[.56,.15,.74],i%2?'995e31':'394153',.195);
    }
    for(const dx of [-1.4,0,1.4])base.box([x+dx,-40.25,11.4],[.68,.12,.33],dx===0?coral:'902328',.18);
    // Fluted lift doors catch the tile reflections. Recessed menu,
    // lanterns and louvres use the same street light as the stalls.
    if(art)for(let j=0;j<152;j++)for(let i=0;i<107;i++){
      const u=x< -50?13+i*1.58:1512+i*1.48;
      const v=(x< -50?246:427)+j*(x< -50?3.43:2.14);
      const pixel=(Math.floor(v)*art.width+Math.floor(u))*4;
      const rgb=art.data.subarray(pixel,pixel+3);
      base.dot([x-4.48+i*.084,-40.42,10.92-j*.0705],normals,.074,tint([...rgb],.8));
    }
    base.box([x,-27,11.3],[10.35,23.6,2.78],iron,.41);
    base.box([x,-32,0],[12,12.7,.17],iron,.4);
  }
}

export function skyTraffic(scene){
  for(let i=0;i<3;i++){
    const car=scene.joint('pod_'+i,'canal');
    const side=i===1?-1:1;
    const shell=i===0?'fbb148':i===1?'637fb6':'d64032';
    car.box([0,0,.4],[5.3,1.93,.83],iron,.18);
    car.box([0,0,.94],[5.42,2.05,.38],shell,.145);
    car.box([-.33*side,0,1.4],[3.31,1.8,.85],coal,.154);
    car.box([-.32*side,0,1.91],[3.18,1.93,.19],shell,.152);
    car.box([.87*side,-.94,1.42],[.9,.19,.48],'3278ab',.14);
    car.box([2.66*side,0,.57],[.27,1.73,.32],'f4fffe',.119);
    car.box([-2.7*side,0,.61],[.25,1.75,.45],coral,.116);
    for(const x of [-1.74,1.74]){
      car.box([x,0,.22],[1.1,2.28,.53],coal,.115);
      car.box([x,0,-.03],[1.1,2.3,.126],sky,.109);
    }
    car.animate(360,q=>{
      const {x,y,z,scale}=trafficAt(q,i);
      return trs([x,y,z],Math.max(.004,scale));
    });
  }
}
