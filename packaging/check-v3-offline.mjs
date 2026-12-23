// Exercise the same WASM compiler, job protocol and bundled asc as the
// standalone browser Studio. No Node compiler subprocess is permitted.
import assert from 'node:assert/strict';
import {readFile,readdir} from 'node:fs/promises';
import {join,relative,sep} from 'node:path';
import {fileURLToPath} from 'node:url';
import {BrowserProject,initSync,v3_pending,v3_provide,v3_clear,v3_set_parser} from '../web-built/editor/engine/studio.js';
import {Runtime,initSync as initRuntime} from '../web-built/runtime/runtime.js';
import {assemblyDocument,assemblyMetadata} from '../src/script-source.mjs';
import {decodeSave} from '../src/save.mjs';

const fixture=new URL('./fixtures/v3-studio/',import.meta.url);
const files=[];
for(const name of await readdir(fixture,{recursive:true,withFileTypes:true})){
  if(!name.isFile())continue;
  const path=join(name.parentPath,name.name);
  files.push([relative(fileURLToPath(fixture),path).split(sep).join('/'),new Uint8Array(await readFile(path))]);
}
initSync({module:await readFile('web-built/editor/engine/studio_bg.wasm')});
initRuntime({module:await readFile('web-built/runtime/runtime_bg.wasm')});
globalThis.self=globalThis;
globalThis.WorkerGlobalScope=Object;
globalThis.location=new URL('https://localhost/studio-sw.js');
const process=globalThis.process;
globalThis.process=undefined;
let compileJob,upgradeProjectFiles,parseSourceJob;
try{({compileJob,upgradeProjectFiles,parseSourceJob}=await import('../web-built/editor/v3-compiler.js'));}finally{globalThis.process=process;}
v3_set_parser(job=>JSON.stringify(parseSourceJob(JSON.parse(job))));
async function run(work){
  for(let attempt=0;attempt<4;attempt++){
    let output,error;
    try{output=work();}catch(e){error=e;}
    const jobs=Object.entries(JSON.parse(v3_pending()));
    if(!jobs.length){if(error)throw error;return output;}
    globalThis.process=undefined;
    try{for(const [key,job] of jobs)v3_provide(key,await compileJob(job));}
    finally{globalThis.process=process;}
  }
  throw Error('Browser compiler retry did not converge');
}
const project=await run(()=>new BrowserProject(files,'test',new Uint8Array(32),0));
const [status,,cart]=project.request('GET','/game.waffle','{}',new Uint8Array());
assert.equal(status,200);
const runtime=Runtime.from_cartridge(cart);
assert.equal(decodeSave(runtime.save_game()).globals.score,'3');
assert.equal(decodeSave(runtime.save_game()).globals.range_total,'6');
assert.equal(decodeSave(runtime.save_game()).globals.instance_result,'7');
assert.equal(decodeSave(runtime.save_game()).globals.recursive_result,'35');
// Edits must be compiled from the actual draft, not the old project.
const draft={events:{init:[{op:'set',scope:'global',name:'score',value:42}]}};
const payload=new TextEncoder().encode(JSON.stringify({...draft,assemblyDocument:assemblyDocument('scripts/game.as',draft),assemblyMetadata:assemblyMetadata('scripts/game.as',draft)}));
const [changed,,reply]=await run(()=>project.request('PUT','/api/game-script','{}',payload));
assert.equal(changed,200,new TextDecoder().decode(reply));
const [ok,,newCart]=project.request('GET','/game.waffle','{}',new Uint8Array());
assert.equal(ok,200);
const updated=Runtime.from_cartridge(newCart);
assert.equal(decodeSave(updated.save_game()).globals.score,'42');
updated.free();runtime.free();project.free();v3_clear();
console.log('Offline browser Studio V3 open, compile, instance defaults, range and draft edit passed.');

// Use the bundled migration path before handing a V2 project to the Rust editor.
const legacyManifest={name:'Legacy upgrade',start:'room',tileSize:16,sprites:{},tiles:{},rooms:{room:{title:'Test',cols:16,rows:16,view:'top_down',entities:[],layers:[]}},gameScript:'scripts/game.ws'};
const legacyFiles=[['project.json',new TextEncoder().encode(JSON.stringify(legacyManifest))],['scripts/game.ws',new TextEncoder().encode('on init\n  global.x = 42\nend\n')]];
let upgraded;
globalThis.process=undefined;
try{upgraded=await upgradeProjectFiles(legacyFiles);}finally{globalThis.process=process;}
assert(upgraded.converted);
const converted=await run(()=>new BrowserProject(upgraded.files,'converted',new Uint8Array(32),0));
const [convertedStatus,,convertedCart]=converted.request('GET','/game.waffle','{}',new Uint8Array());
assert.equal(convertedStatus,200);
const convertedRuntime=Runtime.from_cartridge(convertedCart);
assert.equal(decodeSave(convertedRuntime.save_game()).globals.x,'42');
convertedRuntime.free();converted.free();v3_clear();
console.log('Bundled V2 migration opens and executes the converted project in browser Studio.');
