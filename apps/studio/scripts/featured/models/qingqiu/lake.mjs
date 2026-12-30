import { onBank } from '../../../../src/registries/featured/qingqiu.ts';
import { perches } from '../../../../src/registries/featured/bestiary.ts';
import { tau, tint, trs } from '../surface.mjs';

const seed=i=>{const x=Math.sin(i*148.72+85.4)*8624; return x-Math.floor(x);};

// The distant ridge is registered behind the bowl of the valley. The
// foreground water strips have independent phases and parallax.
export function lake(scene,{width,height,data}, backdropOnly=false) {
  const base=scene.joint('lake');
  const ripples=Array.from({length:6},(_,i)=>{
    const wave=scene.joint('ripple_'+i,'lake');
    wave.animate(72,t=>trs([.45*Math.sin(t*tau*2+i*2.6),0,.065*Math.sin(t*tau*3+i)]));
    return wave;
  });
  for(let j=0;j<height;j+=3) for(let i=0;i<width;i+=3){
    const k=(j*width+i)*4;
    const u=887+(i/width-.5)*2010,v=443+(j/height-.5)*1080;
    const y=106-20*Math.abs(i/width-.5);
    const color=[data[k],data[k+1],data[k+2]];
    if(!backdropOnly && j>height*.55 && color[2]<48 && color[1]<30)continue;
    const far=j<height*.51;
    const at=onBank(u,v,y);
    const pigment=backdropOnly ? color : tint(color,far?.68:.85);
    (far?base:ripples[Math.floor(j/3)%6]).dot(at,[0,-1,0],far?.368:.4,pigment);
  }
  if (backdropOnly) return;
  for(const [id,[u,v,y,w]] of Object.entries(perches)) {
    // The sky whale swims above a luminous eddy. All land animals have
    // a shadow, a mossy top, hanging strata and reflected splinters.
    const airborne=id==='kun';
    const a=onBank(u,v,y);
    const size=(.035+.009*seed(u))*w;
    const near=y<0;
    const height=near?2.77:4.2;
    for (let i=-size;i<size;i+=.32) {
      const r=Math.sqrt(Math.max(0,1-(i/size)**2));
      const end=r*5.4+.28*Math.sin(i*1.31);
      const tile=Math.floor(i*.46+u);
      const f=seed(tile);
      const z=.6*f-.52+Math.abs(i/size)**3*.61*Math.sin(i*.82);
      if(!airborne){
        for(let j=-end;j<=end;j+=.47){
          const color=j<-end+1.56 ? (f>.46?'616826':'659729') : (j<-end+2.8?'484440':'363954');
          const light=.61+.49*seed(tile+Math.floor(j))+.25*seed(i+j);
          const shade=(j>-2 && Math.abs(i)<size*.61)?.39:1;
          base.dot([a[0]+i,y+j,a[2]+z],[0,-.14,.99],.414,tint(color,light*shade));
        }
        const h=r*height*(.25+.84*f);
        for(let k=0;k<h;k+=.35) {
          const c=k===0?(f>.71?'e2b578':'9396a4'):k<.76?'364366':f>.56?'132846':'1e3649';
          base.dot([a[0]+i,y-end+.16*k,a[2]+z-k],[0,-1,0],.321,tint(c,1.15-k*.13));
        }
        if(f>.57 && seed(i)>.41) {
          const length=Math.floor(5+23*seed(tile+1)*seed(i*.4));
          for(let k=0;k<length;k++){
            const bend=.25*Math.cos(k*.46+u);
            const color=k<4?'8d9e2d':k%5===0?'658340':'205938';
            base.dot([a[0]+i+bend,y-end-.2,a[2]+z-k*.179],[0,-1,0],k%5===0?.25:.156,color);
          }
        }
        if(seed(i*3)>.8 && Math.abs(i)>.55*size){
          const rise=1.83*seed(i+u);
          for(let k=0;k<rise;k+=.22)
            base.dot([a[0]+i+k*.31,y-end+.21,a[2]+z+k],[0,-1,0],.197,k>rise-.3?'d6bc44':'678117');
        }
      }
      for(let j=0;j<11;j++){
        if(seed(j+Math.round(i*.61))<.29+.055*j) continue;
        const c=airborne?'619efe':j===0?'5abcda':f>.814?'935837':'215973';
        ripples[j%6].dot([a[0]+i*1.13,y-end,a[2]-(airborne?0:2.61)-j*.32],
          [0,-1,0],.289,tint(c,.81-j*.062));
      }
    }
  }
}
