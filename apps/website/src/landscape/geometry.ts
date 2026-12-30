import type { VoxletEntitySource, VoxletSurfacePoint } from '@voxlet/web/runtime';
import type { Asset } from './catalog';

export const width = 1672, height = 941;
type Dot = { x: number; y: number; z: number; rgb: number; radius: number; patch: string; rank: number };
export type Model = {
  asset: Asset; dots: Dot[]; mask: { kind: 'mask'; size: [number, number]; values: number[] };
};
export function noise(i: number) {
  return Math.abs(Math.sin(i * 91.03) * 54735.75) % 1;
}

// Every item owns its own local surface. Neither rendering nor effects
// sample the colour atlas after import. Negative space stays transparent.
function surface(asset: Asset, dots: Dot[]): Model {
  if (!dots.length) throw Error('空资产 · ' + asset.name);
  let left = Infinity, right = -Infinity, top = Infinity, bottom = -Infinity;
  for (const p of dots) {
    left = Math.min(left,p.x);
    right = Math.max(right,p.x);
    top = Math.min(top,p.y);
    bottom = Math.max(bottom,p.y);
  }
  const w = Math.max(1, right-left), h = Math.max(1, bottom-top);
  const cols = Math.ceil(w/4), rows = Math.ceil(h/4);
  const values = Array.from({ length: cols*rows }, (_, i) => {
    const u = (i % cols + .5) / cols, v = (Math.floor(i/cols) + .5) / rows;
    const wave = .044 * Math.sin(u * w * .032) + .034 * Math.cos(v * h * .056);
    const order = asset.along === 'down' ? v : asset.along === 'right' ? u
      : asset.id === 'town' ? .74 * (1-v) + .26 * u : 1-v;
    const level = .06 + .88 * order + wave + (noise(i) - .5) * .19;
    return Math.round(255 * Math.min(1, Math.max(0, level)));
  });
  for (const p of dots) {
    const col = Math.min(cols-1,Math.floor(cols*(p.x-left)/w));
    const row = Math.min(rows-1,Math.floor(rows*(p.y-top)/h));
    p.rank = values[row*cols+col]/255;
  }
  return { asset, dots, mask: { kind: 'mask', size: [cols,rows], values } };
}

export async function extract(image: HTMLImageElement, catalog: Asset[]) {
  // Prepare the islands alongside the harbor reveal. Yield between groups
  // of rows or assets, keeping the original traversal and point order.
  let deadline=performance.now()+5;
  async function nextFrame(){
    await new Promise<void>(resolve=>requestAnimationFrame(()=>resolve()));
    deadline=performance.now()+5;
  }
  const page = document.createElement('canvas');
  page.width = width;
  page.height = height;
  const c = page.getContext('2d', { willReadFrequently: true })!;
  c.drawImage(image,0,0);
  // Leave the wall clear for the opening room and window instances.
  const light = c.createLinearGradient(673,165,721,226);
  light.addColorStop(0,'#723523');
  light.addColorStop(.72,'#e88037');
  light.addColorStop(1,'#ffce6b');
  c.fillStyle = light;
  c.fillRect(674,166,36,56);
  c.fillStyle = '#602f25';
  c.fillRect(687,165,3,57);
  c.fillRect(674,192,36,3);
  c.fillRect(674,212,36,10);
  const color = c.getImageData(0,0,width,height).data;
  const rgb = (x:number,y:number) => {
    const k = 4*(y*width+x);
    return color[k]*65536+color[k+1]*256+color[k+2];
  };
  c.clearRect(0,0,width,height);
  // Assign ownership once, including occlusions. No building is baked
  // into its parent or the sky. Paint the parent behind detachable pieces.
  // Never blend two ids on antialiased edges. A blended id would give
  // pixels on the edge of a house to a completely unrelated actor.
  const labels = new Uint8Array(width*height);
  // getBBox limits each ownership readback to the local object. This
  // avoids a full 1672 x 941 scan for every small house during the push-in.
  const svg=document.createElementNS('http://www.w3.org/2000/svg','svg');
  const shape=document.createElementNS(svg.namespaceURI!, 'path') as SVGPathElement;
  svg.style.cssText='position:fixed;width:0;height:0;visibility:hidden';
  svg.append(shape);
  document.body.append(svg);
  c.fillStyle = '#fff';
  for (const [i, item] of catalog.entries()) {
    if(performance.now()>=deadline)await nextFrame();
    shape.setAttribute('d',item.path);
    const box=shape.getBBox();
    const x=Math.floor(box.x),y=Math.floor(box.y);
    const w=Math.ceil(box.x+box.width)-x,h=Math.ceil(box.y+box.height)-y;
    c.clearRect(x,y,w,h);
    c.fill(new Path2D(item.path));
    const pixels=c.getImageData(x,y,w,h).data;
    for(let v=0;v<h;v++)for(let u=0;u<w;u++)
      if(pixels[4*(u+v*w)+3]>127)labels[(v+y)*width+u+x]=i+1;
  }
  svg.remove();
  const sets = catalog.map(():Dot[]=>[]);
  const indices = new Map(catalog.map((a,i)=>[a.id,i]));
  function emit(index:number,x:number,y:number,tone:number,backing=false) {
    const item = catalog[index];
    const fine = !backing && item.detail;
    if (!fine && (x%2 || y%2)) return;
    const r=tone>>16, g=tone>>8&255, b=tone&255;
    const lit=r>155 && g>82 && r>b+35;
    const leafy=g>r*1.1 && g>b*.84;
    const patch=backing?'underlay':item.id==='falls'?'water':lit?'light':leafy?'foliage':r+g+b>214?'face':'shade';
    const relief=backing?3:lit?-.9:leafy?-1.2:patch==='shade'?.8:0;
    sets[index].push({x:x-item.pivot[0], y:y-item.pivot[1], z:relief, rgb:tone,
      radius:fine?1.01:1.92, patch, rank:0});
  }
  // The slope is continuous behind the station and the rail viaduct.
  // Sample neighbouring groups of leaves and cliff faces at staggered
  // block sizes, so a large edit does not expose a repeated tile.
  const leaves=[[346,408],[691,372],[469,289],[576,309],[139,337],[743,357]];
  const rocks=[[311,560],[436,585],[284,553],[196,472],[474,632]];
  function slope(x:number,y:number){
    const ledge=434+19*Math.sin(x*.038)+23*Math.cos(x*.014);
    const stone=y>ledge;
    const dx=stone?12:8,dy=stone?22:8;
    const u=x+dy*Math.floor(noise(Math.floor(y/dy))*7);
    const v=y+(stone?0:6*Math.floor(noise(Math.floor(x/24))*4));
    const hash=noise(Math.floor(u/dx)+217*Math.floor(v/dy));
    const regions=stone?rocks:leaves;
    const [sx,sy]=regions[Math.floor(hash*regions.length)];
    const tone=rgb(sx+u%dx,sy+v%dy);
    const r=tone>>16,g=tone>>8&255,b=tone&255;
    return (Math.min(53,r)<<16)+(Math.min(76,g)<<8)+Math.min(111,b);
  }
  function scanRow(y:number){
    for(let x=0;x<width;x++){
      const idx = labels[y*width+x]-1;
      const item=catalog[idx];
      if(!item)continue;
      const tone=rgb(x,y), r=tone>>16, g=tone>>8&255, b=tone&255;
      if(r<6 && g>11 && b-g>29 && b<87)continue;
      if((item.id==='river' || item.id==='boat') && r<34 && b>g)continue;
      if(item.id==='boat' && y>=737 && r<115)continue;
      if((item.id==='cloud_sea'||item.id==='east_cloud') && r<12 && g<43 && b<100)continue;
      if(item.id==='falls' && y>381 && g<71 && r<58)continue;
      emit(idx,x,y,tone);
      if(x%2 || y%2)continue;
      // Reconstruct only the covered terrain. Leave real sky beyond the
      // clifftop. Donors are stone, leaves and rail from this same palette.
      if(item.id==='train' && y>=432-(x-736)*.234) {
        // Continue track perspective under the train, including the bright
        // reflection. Moving the carriage takes its pool of light with it.
        const sx=594+(x-704)%82;
        const sy=Math.round(y+19+.23*(x-694)-.19*(sx-594));
        emit(indices.get('track')!,x,y,rgb(sx,sy),true);
      }else if(item.id==='track' || item.id==='train'){
        if(y>353 && x<Math.min(914,851+(y-353)*.75))
          emit(indices.get('town')!,x,y,slope(x,y),true);
      }else if(item.parent==='town' && y>Math.max(237+8*Math.cos(x*.048)+4*Math.sin(x*.11),340-x*.39) && x<858){
        emit(indices.get('town')!,x,y,slope(x,y),true);
      }else if(item.id==='boat' && Math.abs(y-722-(x-1138)*.21)<12){
        emit(indices.get('river')!,x,y,rgb(x-104,y-22),true);
      }else if(item.parent==='grove' && y>313 && y<365){
        const base=rgb(1202+x%53,326+y%19);
        emit(indices.get('grove')!,x,y,base,true);
      }else if(item.id==='falls' && y>=365 && y<395){
        emit(indices.get('grove')!,x,y,rgb(1392+x%17,y),true);
      }else if(item.id==='dome' && y>124){
        emit(indices.get('dome_isle')!,x,y,rgb(1209+x%15,132+y%10),true);
      }
    }
  }
  for(let y=0;y<height;y++){
    if(y%8===0 && performance.now()>=deadline)await nextFrame();
    scanRow(y);
  }
  return catalog.map((item,i)=>surface(item,sets[i]));
}

// The visitor needs the launch points of the flying fragments, not a
// second copy of the island surfaces already loaded by the renderer.
export type Fragment = [x:number,y:number,rgb:number,threshold:number,shade:boolean];
export const fragmentStep = (asset: Asset) => asset.detail ? 19 : 7;
export function fragmentSamples(model: Model) {
  const points: Fragment[] = [];
  for (let i=0; i<model.dots.length; i+=fragmentStep(model.asset)) {
    const p=model.dots[i];
    points.push([p.x,p.y,p.rgb,Math.round(p.rank*255),p.patch==='shade']);
  }
  return points;
}

export function entity(model: Model): VoxletEntitySource {
  const {asset,dots}=model;
  type Patch = {material:{rgb:[number,number,number]};shape:{kind:'points';points:Record<string,VoxletSurfacePoint>}};
  const patches:Record<string, Patch>={};
  for (const [i,p] of dots.entries()) {
    const section=patches[p.patch]??={material:{rgb:[255,255,255]},shape:{kind:'points',points:{}}};
    section.shape.points['p'+i]={pos:[p.x,p.z,-p.y],normal:[0,-1,0],radius:p.radius,
      material:{rgb:[p.rgb>>16,p.rgb>>8&255,p.rgb&255],emissive:p.patch==='light'?1:0,roughness:1}};
  }
  return {
    entity_id:asset.id,display_name:asset.name,license:'MIT',schema_version:5,
    parts:{body:{role:'body'}},
    params:{growth:{kind:'scalar',min:0,max:1,default_value:1,allow_host:true}},
    representations:{relief:{kind:'surface',spacing:1,double_sided:true,nodes:{body:{patches}}}},
  };
}

export function readEntity(asset: Asset, value: VoxletEntitySource) {
  const rep=value.representations?.relief;
  if(value.entity_id!==asset.id || rep?.kind!=='surface' || !rep.nodes?.body?.patches)
    throw Error('请选择同名的远景粒子资产');
  const rows:{index:number;point:Dot}[]=[];
  for(const [patch,section] of Object.entries(rep.nodes.body.patches)){
    if(section.shape.kind!=='points')throw Error('请保留表面点坐标');
    for(const [id,point] of Object.entries(section.shape.points)){
      const [x,z,v]=point.pos;
      const [r,g,b]=(point.material??section.material).rgb;
      if(![x,z,v,point.radius].every(Number.isFinite)||point.radius<=0 ||
        ![r,g,b].every(n=>Number.isInteger(n)&&n>=0&&n<=255))throw Error('粒子坐标或颜色无效');
      rows.push({index:Number(id.slice(1)),point:{x,z,y:-v,rgb:r*65536+g*256+b,radius:point.radius,patch,rank:0}});
    }
  }
  // Source patches are grouped by material. Restore the original point
  // order so that a round trip also preserves the sampled particle paths.
  rows.sort((a,b)=>a.index-b.index);
  return surface(asset,rows.map(row=>row.point));
}
