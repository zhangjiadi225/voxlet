import { onBank } from '../../../../src/registries/featured/qingqiu.ts';
import { plate } from '../../images.mjs';
import { sculpture, tau, trs } from '../surface.mjs';
import { pairedPlate } from './plate.mjs';
import { cub } from './cub.mjs';

const relative = (a, b) => a.map((v, i) => v - b[i]);
const sets = ['phoenix', 'lotus', 'moon'];

// Fit the enamels around the brow and the embroidered hems around the shoulders.
// The collar turns with the chest. Only the free end of the cape sways.
export const regaliaCamera = {
  target: onBank(322, 590), yaw_rad: 0, pitch_rad: .115, ortho_height_voxels: 46,
};

export function regalia() {
  const scene = sculpture('regalia', 'Qingqiu · Regalia', regaliaCamera);
  cub(scene, pairedPlate('jiuwei'));
  const art = plate('regalia');
  if (art.width !== 1536 || art.height !== 1024) throw Error('Unexpected embroidery atlas');
  for (const [i, name] of sets.entries()) {
    for (const headdress of [true, false]) {
      const socket = headdress ? 'head' : 'bib';
      const base = headdress ? onBank(374,630,-3) : onBank(357,716,0);
      const anchor = headdress ? onBank(365,501,-10) : onBank(407,651,-11);
      const key = name + (headdress ? '_tiara' : '_cape');
      const mount = scene.joint(key, socket, relative(anchor, base));
      mount.dot([0,0,0],[0,-1,0],.003,'f3b568');
      mount.drive('regalia', sets.map((_, n) => [n / 2, trs(undefined, i === n ? 1 : .001)]));
      const jewel = scene.joint(key + '_silk', key);
      if (!headdress) jewel.animate(96, q => trs(undefined, 1, 1.55 * Math.sin(tau * 4 * q - .8), [0,1,0]));
      const width = headdress ? 147 : 206;
      const height = headdress ? 84 : 145;
      for (let y = 0; y < height; y++) for (let x = 0; x < width; x++) {
        const u = (x + .5) / width, v = (y + .5) / height;
        const col = i * 512 + Math.floor(u * 512);
        const row = Math.floor(headdress ? 42 + 366 * v : 472 + 508 * v);
        const at = (col + row * art.width) * 4;
        if (art.data[at+3] < 112) continue;
        const pos = headdress
          ? onBank(365 + x - width/2, 452 + y - .105 * (x - width/2), -11 + 5 * (2*u-1)**2 - .75 * v)
          : onBank(234 + x, 610 + y + 8 * (1-u), -11.6 + 9 * (1-u)**2 + 1.4 * v + .28 * Math.cos(13*u + 3*v));
        const rgb = Array.from(art.data.subarray(at, at+3));
        jewel.dot(relative(pos, anchor), [0,-1,0], .086, rgb);
      }
    }
  }
  return scene;
}
