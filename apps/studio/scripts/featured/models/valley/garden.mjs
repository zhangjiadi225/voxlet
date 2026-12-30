import { sweep, tau, tint, trs } from '../surface.mjs';
import { drift, lerp, noise, unit } from './stone.mjs';

const { abs, sin, cos, hypot, min, max }=Math;

// Taper in both width and value. The outer blade droops from the joint
// and shows a thin bright rim when seen against the side of the hill.
function blade(base,[x,y,z],a,length,lift,bend,r,color) {
  const sx=cos(a),sy=sin(a);
  const portions=Math.ceil(hypot(length,lift)/r);
  for(let i=0;i<portions;i++){
    const t=(i+.5)/portions;
    const h=lift*t+bend*t*(1-t);
    const dz=lift+bend*(1-2*t);
    base.dot([x+sx*length*t,y+sy*length*t,z+h],unit(sx*dz,sy*dz,length),
      r*(1.17-.72*t*t),tint(color,.64+t*.58));
  }
}

function bamboo(base,x,y,z,height,dx,dy,seed) {
  const at=t=>[x+dx*t*t,y+dy*t,z+t*height];
  const dark=seed%3===0;
  const g=dark?'23705c':'759648';
  const r=.053+height*.008;
  sweep(base,[...Array.from({length:4},(_,i)=>[...at(i/4),r]),[...at(1),.027]],
    (_,u,c)=>tint(sin(u*41)>.93?'bec473':g,.76+.28*c),.137);
  for(let j=0;j<4;j++){
    const side=(j%2?-1:1)*(seed%2?-1:1);
    const [u,v,w]=at(.51+j*.159-.08*noise(j+seed));
    const a=seed*2.08+j*.91;
    const head=[u+side*(.3+.33*noise(j+seed)),v+.34*sin(a),w+.25+.13*cos(a)];
    blade(base,[u,v,w],Math.atan2(head[1]-v,head[0]-u),hypot(head[0]-u,head[1]-v),head[2]-w,.16,.053,g);
    for(let i=0;i<5;i++){
      const n=seed*75+j*14+i;
      const color=i===2?'98bc53':dark?'1e6350':'478244';
      blade(base,head,a+i*2.37,.34+.36*noise(n),.38*noise(n+17)-.29,.53,.089,color);
    }
  }
}

function thickets(scene,land) {
  for(const [x,y,amount,h,wind] of [[15.47,-.33,6,4.19,.76],[10.27,2.05,4,2.53,.74],
    [-15.16,-1.81,5,2.48,-.71],[-11.5,1.4,4,2.51,.64],[1.81,6.32,4,2.18,-.36],
    [-2.59,3.9,3,2.61,.41],[-9.84,8.44,7,3.79,-.47]]){
    const z=land(x,y).h;
    const stalks=scene.joint('bamboo_'+Math.round(x),'shore',[x,y,z]);
    const bow=a=>trs([0,0,0],1,a*(1+.14*cos(x)),[0,1,0]);
    stalks.drive('gust',[[0,bow(0)],[.32,bow(4.1)],[.53,bow(12.36)],[.71,bow(9.5)],[1,bow(19.3)]]);
    for(let k=0;k<amount;k++){
      const seed=x*y+k*61;
      const u=x+(noise(seed)-.5)*1.89,v=y+(noise(seed+61.3)-.5)*1.59;
      const p=land(u,v);
      if(!p || p.d<1.36 || p.shore<.16 || (x<-14 && u> -15.08))continue;
      bamboo(stalks,u-x,v-y,p.h-z-.27,h*(.57+.63*noise(19+seed)),wind+noise(seed*16)-.52,noise(seed+6)-.51,k);
    }
  }
}

function trail(base,land) {
  // Follow the actual terracing from the broken steps to the bridge.
  const segments=[
    [[-3.58,.49],[-3.35,-1.32],[-2.74,-3.29],[-.48,-3.59],[1.77,-3.96],[2.92,-4.65]],
    [[-2.74,-3.29],[-5.46,-3.83],[-7.49,-5.53],[-8.31,-5.84]],
    [[7.51,-2.97],[8.7,-3.54],[9.73,-3.82],[10.18,-3.62]],
    [[-13.44,-1.56],[-13.3,-2.81],[-11.9,-4.13],[-10.85,-5.21]],
  ];
  for(const route of segments) {
    for(let j=1;j<route.length;j++) {
      const [x,y]=route[j-1],[u,v]=route[j];
      const n=Math.ceil(hypot(u-x,v-y)/.55);
      for(let k=0;k<n;k++) {
        const a=Math.atan2(v-y,u-x),i=x+k*41;
        const dx=lerp(x,u,k/n),dy=lerp(y,v,k/n);
        for(const side of [-1,1]) {
          const step=.24*side+.09*noise(i+17);
          const px=dx+step*sin(a),py=dy-step*cos(a);
          const {h,d}=land(px,py);
          if(d<1.32 || noise(i+side)<.12)continue;
          const color=noise(i*side)>.4?'81917a':'95966f';
          base.box([px,py,h-.028],[.28+.22*noise(i+9),.31+.21*noise(i+10),.137],color,.143,0,
            a*360/tau+21*noise(i+side)-13);
        }
      }
    }
  }
}

function weeds(base,land) {
  for(let j=0;j<1527;j++){
    const x=36*noise(j*13)-18,y=17.6*noise(j*13+1)-9.8;
    const spot=land(x,y);
    if(!spot || spot.d<1.32 || spot.shore<-.09)continue;
    const mound=drift(x*1.26,y*1.15);
    if(mound<-.053 || (x>-5.86 && x<-2.38 && y>.43) || (x>10.06 && x<13.75 && y>-4.69 && y<-2.39))continue;
    const bank=spot.shore<.38;
    const edge=y<-7 || abs(x)>14 || bank;
    const h=(edge?.66:.36)*(.44+.76*mound+.49*noise(j*13+2));
    const hue=bank?'93b56d':edge?'2f8444':y>2?'257351':'639d47';
    const sun=noise(j*13+5)>.67;
    const pos=[x,y,spot.h-.056];
    base.dot([x,y,spot.h+.037],[0,0,1],min(.34,h*.79),'265654');
    for(let k=0;k<4;k++){
      const seed=j*31+k*41;
      const color=k===0&&sun?'bfd15d':k===3?'3d7142':hue;
      blade(base,pos,j*7+k*2.39,h*(.29+.39*noise(seed)),h*(.49+.46*noise(seed+1)),h*.41,
        max(.051,.045+h*.086),color);
    }
    if(noise(j*13+4)>(edge?.37:.117) || h<.23 || (spot.d<2.37 && abs(x)<2.31))continue;
    const gold=noise(j+8)>.39;
    const rgb=gold?'ffd65d':'ffd5b9';
    for(let i=0;i<4;i++){
      const a=i*2.39+j;
      const u=x+.2*cos(a),v=y+.19*sin(a),w=spot.h+h*(.79+.38*noise(i*63+j));
      const normal=unit(cos(a),sin(a),.79);
      base.dot([u,v,w],normal,.083,gold?'ff912c':'ec8566');
      base.dot([u+.039,v,w+.073],normal,.064,rgb);
    }
  }
}

// Dripping ivy traces the undercut on the far bank and the broken lip.
function ivy(base) {
  const tufts=[[-14.21,-5.39,1.25],[-9.8,-8.82,.5],[-6.94,-9.15,.14],[-3.39,-9.42,.39],
    [-.64,-10.47,1.05],[2.65,-9.35,.49],[7.94,-9.05,.57],[11.12,-8.56,.46],
    [13.48,-6.87,.66],[16.94,-.89,1.76],[13.82,9.32,9.87],[-13.3,10.26,6.39],[-6.76,8.36,5.56]];
  for(const [x,y,z] of tufts)for(let k=0;k<6;k++){
    const a=x+.213*k-.54;
    const height=.42+1.16*noise(a*637);
    for(let i=0;i<height/.11;i++){
      const t=i*.11/height,j=i*17+a;
      const offset=.13*sin(t*2.21+a)+.08*cos(i*2.34);
      const px=a+offset,py=y*(1.008+.028*sin(t*2.91+a));
      const shade=tint(noise(j+21)>.84?'90b650':'2a7559',.63+.38*(1-t));
      base.dot([px,py,z-i*.11],unit(cos(j),Math.sign(y),.61),(.108+.049*noise(j))*(1-.43*t),shade);
    }
  }
}

export function garden(scene,base,land) {
  trail(base,land);
  thickets(scene,land);
  weeds(base,land);
  ivy(base);
}
