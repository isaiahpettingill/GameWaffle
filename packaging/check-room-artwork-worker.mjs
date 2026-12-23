import assert from 'node:assert/strict';
import {drawRoomArtwork} from '../ui/room-artwork.js';

const commands=[];
const ctx=new Proxy({},{
  get(target,key){return target[key]??((...args)=>commands.push([key,...args]));},
  set(target,key,value){target[key]=value;return true;}
});
const frame={
  view:{cols:2,rows:2,border:'open',view:'top_down',layers:[{order:0,collidable:true,cells:[[0,0,'tile',1],[1,0,'tile',0]]}],
    entities:[{sprite:'cat',x:8,y:8,flipX:true,layer:1}]},
  width:32,height:32,size:16,scale:1,backgroundColor:'#101a23',
  previewOnly:false,collisionView:true,hiddenLayers:[],tileArt:{tile:['tile0','tile1']},
  spriteArt:{cat:'cat'},spriteSizes:{cat:[8,8]},sprites:{cat:{}},tiles:{tile:{physics:{mode:'static'}}},
  authoredVariants:{tile:2},previewModes:{tile:['static','one_way']}
};
const images=new Map(['tile0','tile1','cat'].map(name=>[name,{name,width:16,height:16}]));
drawRoomArtwork(ctx,frame,url=>images.get(url));
assert.deepEqual(commands.filter(([op])=>op==='drawImage').map(([,image])=>image.name),['tile1','tile0','cat']);
assert(commands.some(([op,x,y])=>op==='scale'&&x===-1&&y===1));
assert(commands.some(([op,x,y])=>op==='moveTo'&&x===0&&y===1));
commands.length=0;
drawRoomArtwork(ctx,{...frame,hiddenLayers:[0]},url=>images.get(url));
assert.deepEqual(commands.filter(([op])=>op==='drawImage').map(([,image])=>image.name),['cat']);

// Exercise the worker lifecycle with mocked canvas/image APIs. This does not
// replace GPU/browser tests, but covers transfer, cache reuse and cleanup.
const fetched=[],closed=[];
globalThis.fetch=async url=>{fetched.push(url);return {ok:true,blob:async()=>url};};
globalThis.createImageBitmap=async name=>({name,width:16,height:16,close:()=>closed.push(name)});
globalThis.OffscreenCanvas=class{
  constructor(width,height){this.width=width;this.height=height;}
  getContext(){return ctx;}
  transferToImageBitmap(){return {width:this.width,height:this.height};}
};
let reply,transfer;
globalThis.self={postMessage:(value,list)=>{reply=value;transfer=list;}};
await import('../ui/room-artwork-worker.js');
await self.onmessage({data:frame});
assert.equal(reply.bitmap.width,32);
assert.equal(transfer[0],reply.bitmap);
assert.deepEqual(fetched.sort(),['cat','tile0','tile1']);
await self.onmessage({data:frame});
assert.equal(fetched.length,3);
await self.onmessage({data:{...frame,width:16,view:{...frame.view,layers:[],entities:[]}}});
assert.equal(reply.bitmap.width,16);
assert.deepEqual(closed.sort(),['cat','tile0','tile1']);
console.log('Room artwork draw order, collision overlay, image cache and bitmap transfer passed.');
