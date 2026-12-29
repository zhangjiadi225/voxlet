import { canvas, cut } from '../parts';
import { ease, mix } from '../../story/curves';

// Keep the existing 29 editable cels. The closed curve shares its
// endpoints with the painted smile, including the small fang.
const curlFrames=12, jawFrames=16;
export const mouth='M527 446 L605 455 Q592 499 555 494 Q526 482 527 446';

export function smileFrame(t:number,offer:number){
  const curl=ease(-490,205,t);
  // Two unequal accents in the wave, then an easy smile at the hold.
  const jaw=ease(90,600,t)-.28*ease(660,940,t)+.17*ease(970,1220,t)
    -.29*ease(1240,1840,t)-.60*ease(0,380,offer)+.42*ease(710,1120,offer);
  return Math.round(curlFrames*curl+jawFrames*jaw);
}

export function smileTiles(image:HTMLImageElement){
  const laugh=cut(image,[524,442,82,57],mouth);
  return Array.from({length:curlFrames+jawFrames+1},(_,i)=>{
    const smile=Math.min(1,i/curlFrames);
    const open=Math.max(0,(i-curlFrames)/jawFrames);
    if(open===1)return laugh;
    return canvas(laugh.width,laugh.height,c=>{
      const left=mix(19,9,smile),right=mix(63,74,smile);
      const a=mix(17,10,smile),b=mix(24,30,smile),d=mix(22,19,smile);
      if(open>0){
        for(let x=0;x<laugh.width;x++){
          const u=(x+.5-left)/(right-left);
          const seam=mix(mix(a,b,u),mix(b,d,u),u);
          c.drawImage(laugh,x,0,1,laugh.height,x,seam*(1-open),1,laugh.height*open);
        }
      }
      if(open<.35){
        // Taper both corners and keep a warm lower lip as the jaw closes.
        c.globalAlpha=1-ease(0,.35,open);
        const mid=(left+right)/2;
        c.beginPath();
        c.moveTo(left,a);
        c.quadraticCurveTo(mid,b-3.3,right,d);
        c.quadraticCurveTo(mid,b+3.4,left,a);
        c.fillStyle='#8c3728';
        c.fill();
        c.globalAlpha*=.36;
        c.beginPath();
        c.moveTo(mid-8,b+2);
        c.quadraticCurveTo(mid,b+5,mid+6,b+3.5);
        c.strokeStyle='#ffdaa8';
        c.lineWidth=2;
        c.stroke();
      }
    });
  });
}
