// Visitors load scenes from the same art directory as their source images.
// A missing file on the dev server can return the HTML entry point with HTTP 200.
export async function sceneFile(name:'welcome'|'landscape'|'after-rain'){
  const reply=await fetch(import.meta.env.BASE_URL+'art/'+name+'.vxc');
  if(!reply.ok||reply.headers.get('Content-Type')?.includes('text/html')){
    throw Error('Unavailable scene: '+name+'.vxc ('+reply.status+')');
  }
  return new Uint8Array(await reply.arrayBuffer());
}

const art = {
  harbor:'harbor.webp',home:'home.png',greeting:'greeting.png',courier:'courier.png',
  islands:'islands.webp',horizon:'horizon.webp',stride:'stride.webp',
};
export const imageUrl=(id:keyof typeof art)=>import.meta.env.BASE_URL+'art/'+art[id];
export function image(id:keyof typeof art){
  const img=new Image();
  img.src=imageUrl(id);
  return img;
}
