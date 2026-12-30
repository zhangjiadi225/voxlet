import { bead, sweep, tau, trs } from '../surface.mjs';
import { crag, noise } from './stone.mjs';

// Warm jade spring, with a split bamboo spout tied between two uprights.
export function spring(scene,base,land) {
  for(let i=0;i<16;i++){
    const a=i*tau/16,x=11.98+1.56*Math.cos(a),y=-3.53+.979*Math.sin(a);
    const r=.28+noise(i*3)*.23;
    const h=Math.max(.96,land(x,y).h);
    crag(base,x,y,h-.29,h+r*(.45+.36*Math.sin(a)),r+.09,r,i,'7d9485');
  }
  for(const d of [-1,1]) {
    sweep(base,[[12.69,-2.3+d*.132,1.01,.059],[12.64,-2.44+d*.128,2.23,.078]],'769848',.098);
  }
  sweep(base,[[13.42,-1.95,2.43,.147],[12.64,-2.44,2.16,.139],[12.11,-2.83,2.01,.117]],
    (_,u)=>Math.sin(u*19)>.89?'475839':'b9b361',.109);
  sweep(base,[[12.1,-2.84,2.01,.074],[11.96,-2.98,1.78,.046],[11.85,-3.11,.967,.055]],'aeefe3',.07);
  for(let j=0;j<3;j++){
    const cloud=scene.joint('spring_mist_'+j,'shore',[11.75+.43*j,-3.58,.966]);
    for(let i=0;i<21;i++){
      const a=noise(i+31*j)*tau;
      const r=noise(i*13+j)*.38;
      cloud.dot([r*Math.cos(a),r*Math.sin(a),noise(i*86+j)*.24],[0,-1,0],.055*noise(i+114)+.013,'c5ead9');
    }
    cloud.animate(72,t=>{
      const u=(3*t+j/3)%1;
      return trs([.21*Math.sin(u*4+j),0,.08+u*.96],.001+Math.sin(Math.PI*u)**2);
    });
  }
}

// Incised stacked mountain-and-sun sign, with two broken halves of a lintel.
export function stele(base,land) {
  const x=-8.02,y=.15,z=land(x,y).h;
  const block=(w,d,a,h,c)=>base.box([x,y,z+h],[w,d,a],c,.131);
  block(1.34,.91,.47,-.015,'233e50');
  block(1.11,.72,.21,.27,'7a8d79');
  block(.94,.59,1.96,1.28,'253e4f');
  block(1.15,.71,.21,2.184,'446461');
  block(.87,.58,.141,2.32,'6b8866');
  for(const d of [-1,1]){
    base.box([x+.467*d,y,z+1.23],[.097,.62,1.75],'586e68',.11);
    base.box([x,y+d*.309,z+1.23],[.63,.031,1.53],'112839',.128);
    const line=path=>sweep(base,path.map(([a,b])=>[x+a*.26,y+d*.371,z+1.23+b*.26,.029]),'b6ecbe',.066);
    line([[-1,-.47],[-1,-1.67],[0,-1.72],[1,-1.67],[1,-.47]]);
    line([[0,-1.71],[0,-.69],[0,.024]]);
    line([[0,.61],[-.59,1.19],[0,1.88],[.59,1.19],[0,.61]]);
  }
  bead(base,[x,y,z+2.49],.149,'cfa356');
}
