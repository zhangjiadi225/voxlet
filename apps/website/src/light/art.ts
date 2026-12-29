export const side=9;
export const palette=[0,0xffbc49,0xfff4c0,0xff705b,0x66e7df];
export const ink=(index:number)=>'#'+palette[index].toString(16).padStart(6,'0');
const star=[
  '000010000','000010000','000121000','001222100','112222211',
  '001222100','000121000','000010000','000010000',
].join('').split('').map(Number);

// The editor, lit points and lossless download all use the same palette indices.
// A blank board has no lights while editing. Going outside uses the default star.
export function drawing(cells=star){
  // Reflected light follows added paint, including a single coloured
  // centre on an otherwise untouched star.
  const counts=palette.map(()=>0);
  const points:{x:number;y:number;color:number}[]=[];
  cells.forEach((index,i)=>{
    if(!index)return;
    if(star[i]!==index)counts[index]++;
    points.push({x:i%side-4,y:Math.floor(i/side)-4,color:palette[index]});
  });
  const tint=palette[counts.indexOf(Math.max(...counts))]||palette[1];
  return {cells,points,tint,custom:cells.some((value,i)=>value!==star[i])};
}
export type Drawing=ReturnType<typeof drawing>;

export function download(art:Drawing){
  const image=document.createElement('canvas');
  image.width=image.height=side;
  const c=image.getContext('2d')!;
  art.cells.forEach((index,i)=>{
    if(!index)return;
    c.fillStyle=ink(index);
    c.fillRect(i%side,Math.floor(i/side),1,1);
  });
  const link=document.createElement('a');
  link.download='voxlet-light.png';
  link.href=image.toDataURL('image/png');
  link.click();
}
