import {drawRoomArtwork} from './room-artwork.js';

// Cache decoded artwork by revision-specific URL. Drop artwork not used by the
// current room so switching rooms/projects does not accumulate GPU memory.
const assets=new Map();
let surface;
async function load(url){
  if(!url||assets.has(url))return;
  try{
    const response=await fetch(url);
    if(!response.ok)return;
    assets.set(url,await createImageBitmap(await response.blob()));
  }catch{/* Missing art is deliberately drawn as a placeholder. */}
}
self.onmessage=async ({data:frame})=>{
  try{
    const used=new Set([frame.backgroundUrl]);
    for(const layer of frame.view.layers)for(const cell of layer.cells){
      for(const url of frame.tileArt[cell[2]]??[])used.add(url);
    }
    for(const actor of frame.view.entities)used.add(frame.spriteArt[actor.sprite]);
    used.delete(undefined);used.delete(null);used.delete('');
    for(const [url,bitmap] of assets)if(!used.has(url)){bitmap.close();assets.delete(url);}
    await Promise.all([...used].map(load));
    surface??=new OffscreenCanvas(frame.width,frame.height);
    if(surface.width!==frame.width)surface.width=frame.width;
    if(surface.height!==frame.height)surface.height=frame.height;
    drawRoomArtwork(surface.getContext('2d'),frame,url=>assets.get(url));
    const bitmap=surface.transferToImageBitmap();
    self.postMessage({bitmap},[bitmap]);
  }catch(error){self.postMessage({error:error.message});}
};
