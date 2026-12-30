import { garden } from './garden.mjs';
import { spring, stele } from './spring.mjs';
import { shrine } from './shrine.mjs';
import { grove } from './trees.mjs';
import { falls } from './water.mjs';
import { basin } from './basin.mjs';
export function valley(scene,island) {
  const base=scene.joint('shore');
  const land=basin(base,island);
  falls(scene,base);
  grove(scene,base);
  shrine(base,land);
  spring(scene,base,land);
  stele(base,land);
  garden(scene,base,land);
}
