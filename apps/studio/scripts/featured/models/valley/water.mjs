import { sweep, tau, tint, trs } from '../surface.mjs';
import { drift, lerp, noise, smooth, unit } from './stone.mjs';

// Drain the high fall in six ribbons. A ribbon and its travelling white
// water share a pivot at the plunge pool, so neither can float in mid-air.
// The quadratic drop pulls each lip down faster as the headrace dries up.
function spill(scene,origin,height) {
  const strips=Array.from({length:6},(_,i)=>{
    const strip=scene.joint('sluice_'+i,'shore',origin);
    const delay=[.066,.113,.017,.101,.045,.134][i];
    const keys=[[0,trs()]];
    for(let j=0;j<=8;j++) {
      const t=j/8,h=t*t;
      keys.push([delay+.779*t,trs([0,-.06*t,-(.5*height+.38)*h],
        [1,1-.961*h,1-.5*h])]);
    }
    strip.drive('dry',[...keys,[1,keys.at(-1)[1]]]);
    return strip;
  });
  return {
    strip:u=>strips[Math.floor(u*strips.length)],
    local:p=>p.map((v,k)=>v-origin[k]),
  };
}

// The headrace disappears into the cleft. A thin outer sheet breaks into
// ribbons and aerates as it falls. The lower ribbons pass the lip of the isle.
function cataract(scene,base,id,[x,y,z],[ex,ey,ez],width) {
  const fall=z-ez;
  const sluice=id==='spring' ? spill(scene,[ex,ey,ez],fall) : null;
  const surface=(u,v,layer=0)=>{
    const release=smooth(v*4);
    const spray=(.09+.13*Math.sin(u*45+layer))*(v+.2);
    const arc=1-(1-v)**4;
    return [
      lerp(x,ex,v)+(u-.5)*width*(.82+.36*v)+spray*Math.sin(5*v+u*6),
      lerp(y,ey,arc*.82+.18*v)-.17*cosine(u*7.51)+layer*release,
      z-fall*(.36*v+.64*v*v)+.07*Math.sin(u*32+6*v),
    ];
  };
  const n=Math.ceil(width/.07);
  for(let i=0;i<n;i++){
    const u=(i+.5)/n;
    const sheen=.74+.26*noise(i+21);
    const sheet=sluice ? sluice.strip(u) : base;
    for(let j=0;j<=fall/.047;j++) {
      const v=j*.047/fall;
      // The far spill atomises above the cloud bank. Break up its hem to
      // avoid a ruler-straight end when the user orbits under the valley.
      const edgeFade=ez<0 ? smooth((1-v-.156*noise(i+32))/.258) : 1;
      if(edgeFade<.061 || edgeFade<noise(i*817+j)*.74)continue;
      const p=surface(u,v);
      const light=cosine(u*5.44+.048*v)+.6*drift(u*27,v*8);
      const edge=(Math.min(u,1-u)<.067);
      const hue=edge?'d9fcef':light<-.4?'35b5bd':light>.78?'befbf1':'76e0e3';
      sheet.dot(sluice ? sluice.local(p) : p,unit(0,-1,.81*(1-v)**6),.081*edgeFade,tint(hue,sheen));
    }
  }

  // Four independent packets of white water run the same path at staggered
  // phases. Scale to a mist droplet at both ends before re-entering.
  for(let i=0;i<4;i++){
    const packet=scene.joint(id+'_'+i,sluice?.strip(.47).key ?? 'shore');
    for(let j=0;j<n/1.9;j++){
      const u=noise(j*37+16*i), size=.14+noise(329+j*3)*.98;
      const offset=(noise(11*i+j)-.5)*.66;
      for(let k=0;k<size;k+=.061) {
        packet.dot([(u-.5)*width*.956+cosine(u*7.44)*.075,offset*.21+.12*sinus(u*5),k-size*.51+offset],
          [0,-1,0], j%2?.055:.062, j%4?'f3fff4':'9eecf0');
      }
    }
    packet.animate(288,t=>{
      const v=(t*6+i*.25)%1;
      const pos=surface(.5,v,-.25);
      const k=.002+.998*smooth(v*7)*smooth((1-v)*(ez<0 ? 3 : 8));
      return trs(sluice ? sluice.local(pos) : pos,[k,k,k*(.41+v)]);
    });
  }
}
const cosine=a=>Math.cos(tau*a);
const sinus=a=>Math.sin(tau*a);

function whiteWater(scene,x,y,z) {
  const impact=scene.joint('plunge','shore',[x,y,z]);
  impact.dot([0,0,.02],[0,0,1],.092,'e1f5ee');
  impact.drive('dry',[
    [0,trs()],[.53,trs()],[.744,trs([0,0,.04],[1.13,1.13,1.37])],
    [.9,trs([0,0,-.01],[1.19,1.1,.46])],[1,trs([0,0,-.18],[1.27,1.25,.103])],
  ]);
  for (let k=0;k<3;k++) {
    const mist=scene.joint('white_water_'+k,impact.key);
    for(let j=0;j<270;j++){
      const a=j*2.39,r=Math.sqrt(noise(3.7*j+k));
      const top=(1-r)*.75;
      mist.dot([r*Math.cos(a)*1.72,r*Math.sin(a)*.83,top*noise(j+9)],
        [0,0,1],.035+.115*noise(j+31),j%4?'d6fff5':'8dd5d9');
    }
    mist.animate(72,t=>trs([.083*sinus(2*t+k*.63),.07*cosine(2*t),.121+.077*sinus(9*t+k*.39)],
      [1,1,.82+.27*cosine(7*t+k*.39)]));
  }
}

// The foam trails are interrupted near the whale and continue around it.
function current(scene,id,rows) {
  for(let j=0;j<2;j++) {
    const row=scene.joint(id+'_'+j,'shore');
    for (let i=0;i<rows.length;i++) {
      const [x,y,z,r]=rows[i];
      for(let k=0;k<9;k++) {
        const angle=noise(i+j*12+k*47)*tau;
        const arc=Array.from({length:5},(_,n)=>{
          const a=angle+n*.139;
          const d=r*(.54+.36*j+.19*noise(9*i+k));
          return [x+Math.cos(a)*d,y+Math.sin(a)*d*.55,z+.058, .012+.031*Math.sin(n*.78)];
        });
        sweep(row,arc,k%3===0?'e9fff7':'70dcd6',.078,[0,0,1]);
      }
    }
    row.animate(64,t=>trs([.074*cosine(t*3+j*.5),.134*sinus(t*4+j*.5),.018*sinus(t*8+j*.5)]));
  }
}

export function falls(scene,base) {
  cataract(scene,base,'spring',[9.91,8.62,10.66],[9.8,6.69,3.86],2.16);
  cataract(scene,base,'spillway',[4.89,-8.72,-.024],[4.84,-10.06,-3.89],1.74);
  cataract(scene,base,'brook',[7.81,3.12,3.9],[6.97,1.27,1.46],1.26);
  cataract(scene,base,'ford',[6.72,-.26,1.41],[6.05,-2.28,.14],1.13);
  whiteWater(scene,9.8,6.61,3.93);
  current(scene,'eddy',[[7.83,5.37,3.9,1.97],[6.98,1.19,1.48,.55],[4.26,-5.79,.014,.94],[5.92,-2.38,.19,.67],[12,-3.53,.99,.87]]);
}
