import { plate, ffmpeg } from '../../images.mjs';

// Every bone is registered to the same coordinate system as the fox.
// Resample the design once when preparing the pack, never in the player.
export function pairedPlate(id, stride=0) {
  const image=plate(id==='jiuwei'?'qingqiu':'spirits/'+id);
  const {width,height}=image;
  if (width!==1774 || height!==887) {
    image.data=ffmpeg(['-f','rawvideo','-pixel_format','rgba','-video_size',width+'x'+height,
      '-i','pipe:0','-vf','scale=1774:887:flags=lanczos','-frames:v','1','-pix_fmt','rgba','-f','rawvideo'],image.data);
    image.width=1774;
    image.height=887;
  }
  if (id!=='jiuwei') image.cutout=matte(image);
  return {...image,stride};
}

// In a clean plate the navy backdrop extends through negative spaces (e.g.
// a coiled body). Remove only near matches, retaining dark fur and outlines.
function matte({width,height,data}) {
  const open=new Uint8Array(width*height);
  const [r,g,b]=data;
  for (let i=0;i<open.length;i++) {
    const j=4*i;
    if (data[j+3]<120 || (Math.abs(data[j]-r)<=11 && Math.abs(data[j+1]-g)<=13 &&
      Math.abs(data[j+2]-b)<=16)) open[i]=1;
  }
  return open;
}
