import type { VoxletCamera } from '@voxlet/web';

// The lock, the projected lights and the train all use metres in the same
// canal section. X follows the train to the right, Z points up.
// Four voxels per metre keeps the opening boot insert above the renderer’s
// 16-voxel minimum. Scale the whole cast, the projection and the cues once.
export const portScale=4;
export function scaleShot(view:VoxletCamera,factor=portScale):VoxletCamera {
  return {...view,target:view.target.map(v=>v*factor) as VoxletCamera['target'],
    ortho_height_voxels:view.ortho_height_voxels*factor};
}
export const overview = {
  id:'study', name:'Night Port', target:[0,0,47.2] as VoxletCamera['target'],
  yaw_rad:0, pitch_rad:.05, ortho_height_voxels:98,
};
export const portCamera = { ...overview, ...scaleShot(overview) };
export const rail = { duration:18000, y:-13, z:30, span:110, cars:5, pitch:23 };
export const soup=[-53.16,-28.86,6.32] as const;
export const beacons = [
  [-41.6,-19,33.7,'#ff2645'],[41.6,-19,33.7,'#ff2645'],
  [-35,-9,79.5,'#ffa733'],[57,-6,76,'#33e8ff'],
  [37.25,2,94,'#ff2167'],[45,-2,98,'#fa292c'],[-74,2,87,'#09bdff'],
] as const;

export function trainAt(progress:number, car=0) {
  const x=-132+356*progress-rail.pitch*car;
  return {x,scale:Math.max(.001,Math.min(1,.001+.999*(110.22-Math.abs(x))/.22))};
}

export function trafficAt(phase:number,lane:number) {
  const u=(phase*[2,1,3][lane]+[.13,.62,.31][lane])%1;
  const direction=lane===1?-1:1;
  const x=(u*2-1)*96*direction;
  const y=[-22,18,-20][lane];
  const z=[23.3,68,85.4][lane]+Math.sin(u*Math.PI*2)*2.1;
  const scale=Math.min(1,Math.min(u,1-u)*26);
  return {x,y,z,scale,direction};
}

export function footfall(i:number) {
  return {t:i*.5,x:(i%2?-34.46:-39.39)+9.4*Math.floor(i/2),y:i%2?-36.67:-37.33,z:.087};
}
