import type { VoxletCamera, VoxletParticleMotion } from '@voxlet/web';
import { onBank, adultCamera, cubCamera, qingqiuCamera } from './qingqiu.ts';

export type Age = 'cub' | 'guardian';
type Crop = [number, number, number, number];
type Ink = [string, string];
export interface Spirit {
  id: string;
  name: Ink;
  score: Ink;
  motion: VoxletParticleMotion;
  colors: Ink;
  // Registered bounds before the soles are seated on the bank.
  cub: Crop;
  guardian: Crop;
  face: [number, number];
  flying?: boolean;
}

export const spirits: Spirit[] = [
  {id:'jiuwei', name:['Nine tails','九尾'], score:['Nine tails','三尾化九'], motion:'wind', colors:['#60eaff','#ffad42'],
    cub:[125,456,505,770], guardian:[443,17,1706,772], face:[725,454]},
  {id:'huodou', name:['Ember hound','祸斗'], score:['Ember tide','踏火吞星'], motion:'sand', colors:['#ff6c29','#ffb128'],
    cub:[95,433,468,784], guardian:[539,37,1719,783], face:[718,385]},
  {id:'feifei', name:['Feifei','朏朏'], score:['Dreamcatcher','拾梦'], motion:'levitate', colors:['#58f9d5','#ffa457'],
    cub:[106,447,523,793], guardian:[548,29,1631,790], face:[750,524]},
  {id:'baize', name:['Bai Ze','白泽'], score:['Celestial seal','玉角开明'], motion:'scan', colors:['#7bfff1','#ffd994'],
    cub:[136,401,503,781], guardian:[566,42,1695,780], face:[777,327]},
  {id:'yinglong', name:['Rain dragon','应龙'], score:['Tempest','雷雨初生'], motion:'transit', colors:['#5af3cf','#ffbd42'],
    cub:[77,397,480,778], guardian:[500,20,1740,777], face:[626,416]},
  {id:'feiyi', name:['Feiyi','肥遗'], score:['Dry river','赤地流沙'], motion:'sand', colors:['#68ffed','#ff7c37'],
    cub:[88,460,519,808], guardian:[558,30,1704,811], face:[758,316]},
  {id:'bifang', name:['Bifang','毕方'], score:['Fire step','独步生焰'], motion:'wind', colors:['#54e6ff','#ff702a'],
    cub:[184,490,454,820], guardian:[449,12,1679,820], face:[577,314]},
  {id:'kun', name:['Sky whale','灵鲲'], score:['Star ocean','星海潮生'], motion:'ripple', colors:['#569aff','#fff1b4'],
    cub:[50,550,493,785], guardian:[502,21,1747,788], face:[719,448], flying:true},
  {id:'danfeng', name:['Phoenix','丹凤'], score:['Rebirth','焚霞重生'], motion:'eclipse', colors:['#ff9934','#ff4336'],
    cub:[106,488,391,816], guardian:[409,22,1742,802], face:[482,430]},
  {id:'dijiang', name:['Dijiang','帝江'], score:['First breath','混沌初息'], motion:'breathe', colors:['#ff8e73','#ffbc55'],
    cub:[129,488,529,817], guardian:[453,14,1681,820], face:[898,439]},
];

// Keep the original URL stem for nine tails and use one registry for both
// the offline library and the browser. The lake cast has its own sampling.
export const spiritScene = (id: string) => id === 'jiuwei' ? 'qingqiu' : 'qingqiu-' + id;
export const sharedScenes = [...spirits.map(s => spiritScene(s.id)), 'qingqiu-lake', 'regalia'];

export function spiritOf(id: string) {
  return spirits.find(s=>s.id===id) ?? spirits[0];
}

export function placement(s:Spirit,age:Age) {
  const [l,t,r,b]=s[age], cx=(l+r)/2;
  const fox=s.id==='jiuwei', baby=age==='cub';
  const scale=fox?1:Math.min((baby?404:1128)/(r-l),(baby?354:736)/(b-t),baby?1.18:1.07);
  const u=fox?cx:baby?306:1103;
  const v=fox?b:s.flying?709:764;
  const at=onBank(u,v);
  const foot=onBank(cx,b);
  const position=at.map((n,i)=>n-scale*foot[i]) as VoxletCamera['target'];
  const width=(r-l)*scale, height=(b-t)*scale;
  const face=[u+(s.face[0]-cx)*scale,v+(s.face[1]-b)*scale] as const;
  return {scale,position,u,v,width,height,face};
}

export function portrait(s: Spirit, age: Age): VoxletCamera {
  if(s.id==='jiuwei') return age==='cub'?cubCamera:adultCamera;
  const {u,v,width,height}=placement(s,age);
  return { ...qingqiuCamera, target:onBank(u,v-height*.5), yaw_rad:age==='cub'?.06:-.065,
    ortho_height_voxels: Math.max(width*.074,height*.129,37) };
}

// Each pair shares one perch, in projected shore coordinates. The relief
// has depth behind the front rank and rises above it in the last rank.
export const perches: Record<string, [number,number,number,number]> = {
  danfeng:[365,266,38,424], kun:[864,233,57,504], yinglong:[1390,270,43,474],
  bifang:[225,518,17,324], baize:[638,505,24,384], dijiang:[1107,495,20,347], feiyi:[1531,514,15,326],
  feifei:[414,764,-11,391], jiuwei:[883,779,-20,442], huodou:[1346,764,-11,393],
};

export function perch(s:Spirit,age:Age) {
  const [u,v,y,width]=perches[s.id];
  const [l,t,r,b]=s[age];
  const scale=age==='cub' ? Math.min(width*.52/(r-l),145/(b-t)) :
    Math.min(.95*width/(r-l),205/(b-t));
  const foot=onBank((l+r)/2,b);
  const at=onBank(u,v,y);
  const position=at.map((n,i)=>n-scale*foot[i]) as VoxletCamera['target'];
  return {position,scale,at};
}
