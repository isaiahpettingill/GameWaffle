import assert from 'node:assert/strict';
import {readFile} from 'node:fs/promises';
import {compileProject} from '../src/compiler.mjs';
import {pack} from '../src/pack.mjs';
import {parseScript} from '../src/wafflescript.mjs';
import {decodeCbor} from '../src/cartridge.mjs';
import {decodeFrame} from '../src/frame.mjs';
import {encodePng} from '../src/png.mjs';
import {Runtime,initSync} from '../web-built/runtime/runtime.js';

initSync({module:await readFile('web-built/runtime/runtime_bg.wasm')});
const thin=Buffer.alloc(32*32*4);
for(let y=8;y<24;y++)for(let x=12;x<20;x++)thin[(y*32+x)*4+3]=255;
const store={read:(path,encoding)=>path.endsWith('.png')?encodePng(32,32,path.endsWith('fluid.png')?Buffer.alloc(thin.length,255):thin):readFile('demo/'+path,encoding)};
const project={name:'Mass and gravity',start:'pool',tileSize:16,physicsUnits:'pixels',
  sprites:{body:{source:'body.png',physics:{mode:'dynamic',mass:240}},water:{source:'fluid.png',scale:4,physics:{mode:'fluid',drag:0}}},
  rooms:{pool:{cols:16,rows:10,view:'platformer',gravity:240,layers:[],entities:[
    {name:'Body',sprite:'body',x:96,y:72},{name:'Water',sprite:'water',x:96,y:72},
  ]}}};
const scripts=new Map([['body',parseScript('on start\n  global.starting_mass = math.round(entity.mass)\nend\non tick\n  global.gravity = math.round(physics.gravity())\nend')]]);
for(const [physicsModel,expectedMotion] of [['legacy',-1],['collider',1]]){
  const compiled=await compileProject('demo',{project:{...project,physicsModel},scripts,store});
  assert.equal(compiled.runtimeAbi,physicsModel==='collider'?28:19);
  const runtime=Runtime.from_cartridge(pack(compiled));
  runtime.advance_buttons(0,12);
  const frame=decodeFrame(runtime.snapshot());
  const body=frame.actors.find(actor=>actor.name==='Body');
  const globals=decodeCbor(runtime.inspect_actor(body.id)).globals;
  assert.equal(Math.sign(body.y-72),expectedMotion,`${physicsModel} buoyancy uses its defined mass model`);
  assert.equal(globals.starting_mass,'240');
  assert.equal(globals.gravity,'240');
  runtime.free();
}
const strict={...project,physicsModel:'collider'};
const configure=physics=>({...strict,sprites:{...strict.sprites,body:{...strict.sprites.body,physics}}});
const compile=(project,entityScripts=scripts)=>compileProject('demo',{project,scripts:entityScripts,store});
await assert.rejects(compile(configure({mode:'dynamic',mass:240,density:1})),/choose fixed mass or density/);
await assert.rejects(compile(configure({mode:'static',mass:240})),/fixed mass requires a Dynamic body/);
await assert.rejects(compile(configure({mode:'dynamic',density:.5}),new Map([['body',parseScript('on init\n  init_properties\n    property mass = 240\n  end\nend')]])),/choose fixed mass or density/);
const mixed=structuredClone(strict);
mixed.rooms.pool.entities[0].physics={density:1};
await assert.rejects(compile(mixed),/choose fixed mass or density/);
const densityOnly=configure({mode:'dynamic',density:.5});
assert.deepEqual(pack(await compile(densityOnly)),pack(await compile({...densityOnly,physicsModel:'legacy'})),
  'Density-only models use the same cartridge and ABI');
const disabled={...densityOnly,sprites:{...densityOnly.sprites,body:{...densityOnly.sprites.body,gravityMode:'room'}}};
const gravityScript=new Map([['body',parseScript('on tick\n  apply_gravity(none)\nend')]]);
await assert.rejects(compile(disabled,gravityScript),/requires Script-controlled gravity/);
for(const [control,gravity,program,wanted] of [
  ['room',240,new Map(),1],['room',0,new Map(),0],['room',-240,new Map(),-1],
  ['script',240,new Map(),0],['script',240,gravityScript,1],
]){
  const dry=structuredClone(densityOnly);
  dry.rooms.pool.gravity=gravity;
  dry.rooms.pool.entities.pop();
  dry.sprites.body.gravityMode=control;
  const runtime=Runtime.from_cartridge(pack(await compile(dry,program)));
  runtime.advance_buttons(0,12);
  const body=decodeFrame(runtime.snapshot()).actors.find(actor=>actor.name==='Body');
  assert.equal(Math.sign(body.y-72),wanted,`${control} gravity at ${gravity} px/s²`);
  runtime.free();
}
console.log('Passed exclusive mass properties, collider buoyancy, gravity control, and legacy behavior');
