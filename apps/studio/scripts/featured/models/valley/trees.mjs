import { bead, sweep, tau, tint, trs } from '../surface.mjs';
import { drift, noise, unit } from './stone.mjs';

// Gnarled and windward on the outside of the crown, warm bark in the sun.
const bark=([x,y,z],u,c,s)=>{
  const light=s*.32+c*.18+.18*drift(x*5,y*5)+.084*Math.sin(u*23+c*5);
  const lichen=z>6 && s>.52 && Math.sin(z*8+x*6)>.41;
  return tint(lichen?'758456':light>.25?'7a4332':'3d2430',.92+light*.65);
};
const vermilion=['51172e','721a34','972033','c83227','fc9529'];
const pine=['13354a','103b42','10524e','2a7953','86a949'];

// Each crown follows a flattened, broken fan over the corresponding branch.
// Short leaves spill beyond the main mass and pick up mustard highlights.
function needles(joint,at,w,depth,angle,seed,palette,space) {
  const [x,y,z]=at;
  const step=space*(.87+noise(31*seed)*.28);
  const sx=Math.cos(angle),sy=Math.sin(angle);
  for(let j=-Math.ceil(depth/step);j<=depth/step;j++) {
    for(let i=-Math.ceil(1.15*w/step);i<=1.15*w/step;i++) {
      const u=i*step,v=j*step,n=seed*1237+i*71+j*991;
      const cloud=drift(u*3+seed,v*3.5);
      const feather=drift(u*6.71,v*5.39+seed);
      const radial=Math.hypot(u/w,v/depth)+.13*cloud+.07*feather;
      if (radial>1.035+.17*noise(n+7))continue;
      const h=(1-radial)*Math.min(.52,w*.41)+.11*cloud+.068*feather;
      const ax=x+sx*u-sy*v, ay=y+sy*u+sx*v;
      const center=z+.128*u+.103*v+.11*Math.sin(1.73*u+seed);
      const bright=cloud+.28*feather+.17*noise(n)+.22*u;
      const col=palette[bright>.76?4:bright>.08?3:2];
      const shade=1.06-.23*radial+.11*noise(n+3);
      joint.dot([ax,ay,center+h],unit(u/w,v/depth,.98),step*1.08,tint(col,shade));
      joint.dot([ax,ay,center-h*.34-.12],[0,0,-1],step*1.14,tint(palette[bright>.16?1:0],shade));
      if(radial>.57 || noise(n+11)>.846) {
        const f=.24+noise(n+15)*.149;
        joint.dot([ax+sx*f,ay+sy*f,center+h+.02],unit(.44,-.64,.79),step*.743,palette[bright>.44?4:3]);
        joint.dot([ax+sx*f*.62,ay+sy*f*.62,center+h+.049],unit(.54,-.42,.91),step*.87,col);
      }
    }
  }
}

function charms(scene,branch,local) {
  // A ribbon and bell on a single pivot so the clapper follows the bough.
  const mounts=[[-13.98,4.32,7.81,.92],[-15.74,3.47,8.34,1.49],[-7.53,4.87,10.49,1.44],[-9.47,5.38,10.59,.91]];
  for(const [i,[x,y,z,length]] of mounts.entries()){
    const pin=scene.joint('knot_'+i,branch.key,local([x,y,z]));
    pin.dot([0,0,0],[0,0,-1],.074,'b3491a');
    const tip=a=>trs([0,0,0],1,-a,[0,1,0]);
    const pull=1+.15*Math.sin(i*2);
    pin.drive('gust',[[0,trs()],[.31,tip(22*pull)],[.54,tip(45*pull)],[.73,tip(34*pull)],[1,tip(63*pull)]]);
    const charm=scene.joint('vow_'+i,pin.key);
    charm.box([0,0,-length*.49],[.052,.046,length],'ba5723',.085);
    charm.lathe([0,0,-length],[[.19,-.11],[.155,-.02],[.095,.1],[.024,.151]],'ffc765',.074,.4);
    bead(charm,[0,0,-length-.147],.065,'ffe569',.43);
    charm.box([0,0,-length-.336],[.087,.079,.38],'eb4020',.073,.11);
    charm.animate(60,t=>trs([0,0,0],1,6+7*Math.sin(t*tau*3+i*.524)+4*Math.cos(t*tau*5+i),[0,1,0]));
  }
}

// Loose leaf sprays start buried in the crown, drifting farther than
// the bough as the gust increases. Idle wind continues between cues.
function scatter(scene,branch,anchor,i) {
  const seed=i*73;
  const puff=scene.joint('puff_'+i,branch.key,anchor);
  puff.dot([0,0,0],[0,0,1],.053,'ea591f');
  const drift=t=>trs([t*(3.4+.92*Math.sin(seed)),-t*(.64+.38*Math.sin(seed)),-.92*t*t],
    .003+.997*t,31*t,[0,1,0]);
  puff.drive('gust',[[0,drift(0)],[.16+.051*i,drift(0)],[.74,drift(.71)],[1,drift(1)]]);
  const spray=scene.joint('windfall_'+i,puff.key);
  for(let k=0;k<19;k++) {
    const x=5.61*(noise(seed+k)-.5), y=2.7*(noise(seed*3+39*k)-.5);
    const z=2.41*(noise(seed+35*k)-.5);
    const col=k%2?'ffd061':'db401c';
    const n=unit(Math.sin(7*k),-1,Math.cos(4*k));
    spray.dot([x,y,z],n,.068,col);
    spray.dot([x+.092,y,z+.092*n[2]],n,.054,col);
    spray.dot([x-.059,y,z-.083*n[2]],n,.05,'fa7824');
  }
  spray.animate(80,t=>trs([.38*Math.sin(tau*3*t+i),0,.31*Math.sin(tau*4*t+i)],1,
    24*Math.sin(tau*3*t+i),[1,0,0]));
}

function oldPine(scene,base) {
  // The two twisting trunks split at the elbow. Several roots remain
  // exposed on the cliff side, keeping the tree anchored from behind.
  const limbs=[
    [[-12.65,4.27,4.02,.92],[-12.08,4.6,6.29,.85],[-13.06,4.96,7.48,.722],[-12.62,5.02,8.78,.574],
     [-10.58,5.23,9.08,.441],[-10.41,5.78,10.53,.392],[-11.07,5.7,11.48,.253],[-9.59,5.91,12.74,.088]],
    [[-12.37,4.84,7.21,.56],[-13.46,4.88,8.24,.42],[-14.82,5.32,8.78,.4],[-14.89,5.51,10.06,.312],
     [-13.68,5.52,10.89,.25],[-13.51,6.32,11.94,.184],[-14.84,6.2,12.48,.029]],
    [[-12.24,5.06,8.69,.354],[-11.91,4.93,9.65,.21],[-12.33,4.61,10.62,.141],[-11.51,4.28,11.22,.031]],
    [[-14.88,5.49,9.68,.27],[-15.86,5.97,10.34,.22],[-16.38,6.29,11.18,.054]],
    [[-13.02,4.71,7.86,.373],[-14.14,4.43,7.74,.334],[-15.69,3.5,8.27,.227],
     [-16.48,3.21,9.03,.151],[-17.54,3.48,9.17,.023]],
    [[-15.98,3.37,8.48,.131],[-17.31,3.59,8.56,.093],[-18.5,4.08,8.91,.041]],
    [[-10.35,5.73,10.08,.294],[-9.11,5.21,10.72,.228],[-7.67,5.04,10.48,.155],
     [-6.9,4.93,11.08,.111],[-5.35,5.41,11.08,.033]],
    [[-7.69,4.93,10.48,.144],[-8.41,4.11,11.04,.103],[-7.94,3.84,11.54,.026]],
    [[-10.65,5.66,11.17,.19],[-9.51,6.37,11.37,.159],[-8.82,6.61,12.06,.028]],
    [[-12.97,5.11,7.62,.397],[-13.44,6.59,8.57,.267],[-12.93,8.07,9.19,.159],[-13.82,8.9,9.88,.055]],
    [[-13.48,6.69,8.71,.237],[-11.66,7.84,9.47,.176],[-11.51,8.26,10.61,.041]],
    [[-12.58,4.57,7.12,.399],[-11.56,4.76,7.89,.316],[-10.01,5.39,7.81,.139],
     [-8.67,6.28,8.41,.075],[-7.81,6.73,8.13,.033]],
  ];
  const roots=[
    [[-12.2,4.63,6.67,.571],[-13.64,4.12,5.95,.387],[-14.51,3.33,5.96,.263],
     [-15.02,3.07,4.56,.183],[-16.11,2.77,3.13,.083]],
    [[-12.53,4.51,6.72,.394],[-12.41,3.09,6.27,.39],[-12.03,2.47,5.44,.28],
     [-12.31,1.88,4.48,.188],[-11.44,1.6,3.67,.094]],
    [[-12.51,4.76,6.47,.437],[-11.4,4.39,6.59,.313],[-10.61,3.29,5.76,.192],[-10.18,2.72,4.91,.081]],
    [[-12.6,4.6,6.65,.424],[-11.27,5.57,6.7,.313],[-10.35,6.39,6.33,.209],[-8.67,7.5,5.62,.034]],
  ];
  const pivot=limbs[0][2].slice(0,3);
  const local=p=>p.map((v,k)=>k<3 ? v-pivot[k] : v);
  const branch=scene.joint('windward','shore',pivot);
  const bend=a=>trs([0,0,0],1,a,[0,1,0]);
  branch.drive('gust',[[0,bend(0)],[.24,bend(.85)],[.56,bend(5.56)],[.72,bend(4.28)],[1,bend(9.46)]]);
  for(const path of [...roots,limbs[0].slice(0,3)])sweep(base,path,bark,.128);
  limbs[0]=limbs[0].slice(2);
  const raisedBark=(p,u,c,s)=>bark(p.map((v,k)=>v+pivot[k]),u,c,s);
  for(const path of limbs)sweep(branch,path.map(local),raisedBark,.128);
  charms(scene,branch,local);
  const masses=[
    [[-15.26,6.17,12.34,1.53,.98,.08],[-13.67,6.07,12.28,1.41,1.31,-.33],
      [-12.77,5.78,11.62,1.62,.91,.56],[-13.94,5.36,11.14,1.43,1.08,.17]],
    [[-16.29,6.1,11.19,1.52,1.01,.24],[-17.46,4.71,10.7,1.02,.77,-.17],
      [-16.67,3.56,9.26,1.63,.99,.05],[-18.32,4.16,8.87,1.28,.79,-.13],[-15.5,3.45,9.06,1.23,1.03,.49]],
    [[-11.07,5.21,12.27,1.93,1.47,.15],[-9.51,5.94,12.86,1.92,1.23,.01],
      [-8.27,6.06,12.37,1.49,.91,-.36],[-10.87,4.36,11.38,1.27,.89,-.52]],
    [[-7.95,4.31,11.52,1.2,1.01,.15],[-6.88,5.21,11.13,1.32,1.2,.4],
      [-5.43,5.61,11.36,1.29,.85,-.23],[-8.91,5.62,10.92,1.08,.94,-.28]],
    [[-13.04,8.86,9.98,1.98,1.22,.3],[-11.69,8.21,10.43,1.42,1.02,.04],
      [-14.54,8.12,9.73,1.24,.73,-.22],[-8.17,6.63,8.58,1.5,.87,.16]],
  ];
  for(const [i,mass] of masses.entries()){
    const anchor=mass[0].slice(0,3);
    const joint=scene.joint('phoenix_bough_'+i,branch.key,local(anchor));
    scatter(scene,branch,local(anchor),i);
    for(const [j,[x,y,z,w,d,a]] of mass.entries()){
      needles(joint,[x-anchor[0],y-anchor[1],z-anchor[2]],w,d,a,j+i*7,vermilion,.166);
    }
    joint.animate(61,t=>{
      const wind=Math.sin(t*tau*3+i*.55)+.21*Math.cos(t*tau*7+i);
      return trs([.039*wind,.007,.028*wind],1,1.84*wind,[0,1,0]);
    });
  }
}

export function grove(scene,base) {
  oldPine(scene,base);
  const sprigs=[
    [12.81,9.09,11.84,.57,1],[14.31,8.06,9.83,1.09,1],[6.84,8.13,8.97,.89,-1],
    [15.36,6.87,7.84,.975,1],[16.66,4.05,5.99,.76,-1],[5.99,7.54,7.08,.72,-1],
    [11.78,5.4,5.28,.55,1],[3.69,6.15,4.05,1.04,-1],[-5.87,5.78,4.91,.56,-1],
    [-15.89,.22,2.22,1.09,-1],[15.01,2.58,4.12,.86,1],[-6.5,7.31,5.75,1.12,1],
  ];
  for(const [i,[x,y,z,s,j]] of sprigs.entries()){
    const v=(a,b,c,r)=>[x+a*s*j,y+b*s,z+c*s,r*s];
    sweep(base,[v(0,0,-.4,.27),v(.14,.03,.81,.18),v(.88,0,1.07,.149),v(.81,.24,1.55,.12),
      v(.32,.33,1.83,.107),v(.42,.42,2.28,.043)],bark,.14);
    sweep(base,[v(.73,0,.94,.144),v(1.11,.04,1.05,.114),v(1.57,-.27,1.67,.051)],bark,.117);
    sweep(base,[v(.3,.37,1.87,.104),v(-.37,0,1.65,.093),v(-.87,.16,1.86,.022)],bark,.11);
    for (const [dx,dy,h,w] of [[.37,.44,2.31,1.29],[-.76,.13,1.95,.91],[1.57,-.25,1.72,.81]]) {
      needles(base,v(dx,dy,h,0).slice(0,3),w*s,w*s*.69,.12,i*21+dx,pine,.163);
    }
  }
}
