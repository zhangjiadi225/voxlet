// A transient surface loss can skip a submission on any live canvas.
export const frameSkipped = Symbol('frame skipped');

// A missing file on the dev server can return the HTML entry point with HTTP 200.
async function resource(path:string){
  const reply=await fetch(import.meta.env.BASE_URL+path);
  if(!reply.ok||reply.headers.get('Content-Type')?.includes('text/html')){
    throw Error('Unavailable asset: '+path+' ('+reply.status+')');
  }
  return reply;
}
export async function sceneFile(name:'welcome'|'landscape'|'after-rain'|'courier-stand'|'courier-stride'){
  const reply=await resource('art/'+name+'.vxc');
  return new Uint8Array(await reply.arrayBuffer());
}
export async function entities(path:'art/instances.json'|'art/fragments.json'|'__edit/islands.json'|'__edit/window.json'|'__edit/walker.json'){
  return (await resource(path)).json();
}
export const localArtwork=import.meta.env.DEV&&import.meta.env.LOCAL_ARTWORK;
export const localScenery=import.meta.env.DEV&&import.meta.env.LOCAL_SCENERY;
export async function original(id:'home'|'greeting'|'courier'|'harbor'|'horizon'|'islands'){
  const scenery=id==='harbor'||id==='horizon'||id==='islands';
  if(!(scenery?localScenery:localArtwork))throw Error('Set VOXLET_ARTWORK_DIR for local artwork');
  const img=new Image();
  const file=id+(scenery?'.webp':'.png');
  img.src=import.meta.env.BASE_URL+'__edit/'+file;
  try{await img.decode();}catch{throw Error('Check VOXLET_ARTWORK_DIR for '+file);}
  return img;
}
