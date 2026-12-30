// World-space perches. The same identifiers name rig joints and host parameters.
export const island = [
  { id: 'jiuwei', en: 'Nine tails', zh: '九尾', at: [0,-6.3,1.07], yaw: 24 },
  { id: 'huodou', en: 'Ember hound', zh: '祸斗', at: [8.92,-5.9,0.62], yaw: -39 },
  { id: 'feifei', en: 'Feifei', zh: '朏朏', at: [-9.9,-6.22,0.46], yaw: 35 },
  { id: 'baize', en: 'Bai Ze', zh: '白泽', at: [-6.43,-1.34,2.12], yaw: 26 },
  { id: 'yinglong', en: 'Rain dragon', zh: '应龙', at: [4.41,0.16,2.26], yaw: -22 },
  { id: 'feiyi', en: 'Twin-tail', zh: '肥遗', at: [12.55,-0.03,1.8], yaw: -29 },
  { id: 'bifang', en: 'Bifang', zh: '毕方', at: [-13.54,-0.21,3.02], yaw: 33 },
  { id: 'kun', en: 'Sky whale', zh: '灵鲲', at: [7.85,5.39,3.9], yaw: -26 },
  { id: 'danfeng', en: 'Phoenix', zh: '丹凤', at: [-9.22,3.24,5.65], yaw: 18 },
  { id: 'dijiang', en: 'Dijiang', zh: '帝江', at: [-0.76,2.95,4.39], yaw: 8 },
] as const;

// Native cameras have a 16-voxel minimum height. A threefold cast scale
// allows a single animal to fill the shot without cropping a flat image.
export const islandScale = 3;
export const islandPoint = (x: number,y: number,z: number): [number,number,number] =>
  [x*islandScale,y*islandScale,z*islandScale];

export const islandCamera = {
  id: 'study', name: 'Valley of the Ten', target: islandPoint(0,0,4.65),
  yaw_rad: 0, pitch_rad: .39, ortho_height_voxels: 24.8 * islandScale,
};
