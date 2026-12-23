import assert from 'node:assert/strict';
import {parseScript} from '../src/wafflescript.mjs';
import {formatV3} from '../src/v3/source.mjs';
import {encodeCbor,decodeCbor} from '../src/cartridge.mjs';
import {compileJob} from '../web-studio/v3-compiler.mjs';

// Exercise the same RPC handler used by the packaged module worker.
let reply;
globalThis.self={postMessage:message=>reply=message};
await import('../ui/script-worker.js');
async function job(action,args){
  await self.onmessage({data:{id:123,action,args:{...args,base:'http://localhost/p/example/'}}});
  assert.equal(reply.id,123);
  return reply;
}
const unit=parseScript('on tick\n  wait(1)\nend');
const source=formatV3(unit);
const roundTrip=await job('validate',{source,moduleName:'',v3:true,original:unit});
assert(!roundTrip.error,roundTrip.error?.message);
assert.deepEqual(roundTrip.result.unit.events,{...unit.events});
const formatted=await job('format',{unit,v3:true,moduleName:''});
assert.equal(formatted.result,source);
const encoded=await job('document',{path:'scripts/editor.as',unit});
assert.equal(encoded.result.assemblyMetadata.version,1);
assert.equal(encoded.result.assemblyDocument.trim(),source.trim());
const bytes=encodeCbor({thumb:new Uint8Array([1,2,3])});
assert.deepEqual((await job('cbor',{bytes:bytes.buffer.slice(bytes.byteOffset,bytes.byteOffset+bytes.byteLength)})).result.thumb,new Uint8Array([1,2,3]));
const manifestBytes=new TextEncoder().encode(JSON.stringify({project:{rooms:{room:{entities:[{sprite:'cat'},{sprite:'cat'}]}}}})).buffer;
const manifest=await job('manifest',{bytes:manifestBytes});
assert.equal(manifest.result.value.project.rooms.room.entities[1].name,'cat 2');
assert.equal(manifest.result.snapshot,JSON.stringify(manifest.result.value.project));
const thumbs=encodeCbor({spritePreviews:{cat:new Uint8Array([1,2,3])}});
const preview=await job('previews',{bytes:thumbs.buffer.slice(thumbs.byteOffset,thumbs.byteOffset+thumbs.byteLength)});
assert.equal(preview.result.hashes['sprite/cat'].length,64);
assert((await job('validate',{source:'const =',v3:true,moduleName:''})).error);
const parsed=decodeCbor(await compileJob({kind:'parse-batch',jobs:{
  good:{source,moduleName:''},bad:{source:'const =',moduleName:''}
}}));
assert.deepEqual(parsed.good.events,{...unit.events});
assert(!Object.hasOwn(parsed,'bad'));
console.log('Editor worker RPC, source round trip, errors, CBOR transfer and native parse batch passed.');

// State serialization and history restoration are offloaded too. The index
// must not contain the full map, and patches must preserve unrelated edits.
const state={rooms:{room:{gravity:1,script:'old.as',layers:[{cells:[[0,0,'tile']]}]}},sprites:{cat:{}},tiles:{tile:{source:'tile.png'}},name:'Game'};
const first=(await job('snapshot',{value:state})).result;
assert.equal(first.index.rooms.room,true);
assert.equal(first.index.sprites.cat,true);
assert.equal(first.index.tiles,JSON.stringify(state.tiles));
state.rooms.room.layers[0].cells.push([1,0,'tile']);
const second=(await job('snapshot',{value:state})).result;
assert.notEqual(first.snapshot,second.snapshot);
const restored=(await job('restore-project',{snapshot:first.snapshot})).result;
assert.equal(restored.value.rooms.room.layers[0].cells.length,1);
const patched=(await job('patch-project',{snapshot:second.snapshot,changes:[
  {path:['rooms','room','gravity'],remove:true},
  {path:['rooms','room','script'],value:'new.as'},
  {path:['rooms','deleted','script'],value:'ignored.as'}
]})).result;
const after=JSON.parse(patched.snapshot);
assert(!Object.hasOwn(after.rooms.room,'gravity'));
assert.equal(after.rooms.room.script,'new.as');
assert.equal(after.rooms.room.layers[0].cells.length,2);
assert.equal((await job('tiles-changed',{tiles:state.tiles,baseline:first.index.tiles})).result,false);
assert.equal((await job('tiles-changed',{tiles:{},baseline:first.index.tiles})).result,true);
assert.equal((await job('stringify',{value:first.snapshot})).result,JSON.stringify(first.snapshot));
console.log('Project state snapshots, undo restore, saved-baseline patching and recovery encoding passed.');
