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
export async function entities(path:'art/window.json'|'__edit/window.json'|'__edit/walker.json'){
  return (await resource(path)).json();
}
export const localArtwork=import.meta.env.DEV&&import.meta.env.LOCAL_ARTWORK;
export async function original(id:'home'|'greeting'|'courier'){
  if(!localArtwork)throw Error('Set VOXLET_ARTWORK_DIR for local artwork');
  const img=new Image();
  img.src=import.meta.env.BASE_URL+'__edit/'+id+'.png';
  try{await img.decode();}catch{throw Error('Check VOXLET_ARTWORK_DIR for '+id+'.png');}
  return img;
}

const art = {
  harbor:'harbor.webp',
  islands:'islands.webp',horizon:'horizon.webp',stride:'stride.webp',
};
export const imageUrl=(id:keyof typeof art)=>import.meta.env.BASE_URL+'art/'+art[id];
export function image(id:keyof typeof art){
  const img=new Image();
  img.src=imageUrl(id);
  return img;
}
