import assert from 'node:assert/strict';
import {compileV3,lowerV3} from '../src/v3/compiler.mjs';
import {V3Runtime} from '../src/v3/runtime.mjs';
import {formatV3,parseV3} from '../src/v3/source.mjs';

const module={routines:{score:{params:['n'],result:{calc:'multiply',left:{param:'n'},right:2}}}};
const source={
  imports:['Scoring'],
  events:{tick:[{op:'repeat',times:3,body:[
    {op:'change',scope:'local',name:'score',value:{call:'Scoring.score',args:[2]}},
    {op:'wait',ticks:2}
  ]},{op:'velocity',x:{real:1.25},y:0},{op:'set',scope:'global_string',name:'message',value:'Ready!'}],
  a:[{op:'wait',ticks:4}]}
};
const edit=formatV3(source);
const roundTrip=parseV3(edit);
assert.deepEqual(roundTrip.events,source.events);
assert.deepEqual(roundTrip.imports,source.imports);
const moduleSource=formatV3(module,'Scoring');
assert.match(moduleSource,/export class Scoring/);
assert.deepEqual(parseV3(moduleSource,{moduleName:'Scoring'}).routines.score.result,module.routines.score.result);
assert.throws(()=>parseV3(moduleSource),/Create a module/);
assert.throws(()=>parseV3('export class Different {}',{moduleName:'Scoring'}),/Create a module/);
assert.deepEqual(parseV3('export class Scoring { field: i64; }',{moduleName:'Scoring'}).collections.types.Scoring.field,{type:'integer'});
assert.throws(()=>parseV3('export function on_tick(): void { new Foo(); }'),/Blockly-compatible/);
assert.throws(()=>lowerV3({events:{tick:[{op:'unknown'}]}}),/Unsupported V3 block/);
const artifact=await compileV3(roundTrip,{modules:{Scoring:module}});
assert(WebAssembly.validate(artifact.wasm));
const logs=[];
const make=()=>{const r=new V3Runtime({invoke(...args){logs.push(args);}});r.register('game',artifact);return r;};
const r=make();r.start('game',1,'tick');r.start('game',2,'tick');r.start('game',1,'a');
r.resume(0);assert.equal(r.frames.size,3);
const saved=JSON.parse(JSON.stringify(r.save()));
const restored=make();restored.restore(saved);
for(let tick=1;tick<=8;tick++)restored.resume(tick);
assert.equal(restored.frames.size,0);
assert.deepEqual(logs,[['command.velocity',[1.25,0n],1,'tick'],['command.velocity',[1.25,0n],2,'tick']]);
assert.equal(restored.state.get(JSON.stringify(['local',1,'score','integer'])),12n);
assert.equal(restored.state.get(JSON.stringify(['local',2,'score','integer'])),12n);
assert.equal(restored.state.get(JSON.stringify(['global',0,'message','string'])),'Ready!');
assert.deepEqual(restored.save(),JSON.parse(JSON.stringify(restored.save())));
const hostile=structuredClone(saved);hostile.frames[0][1].pc=9999;assert.throws(()=>make().restore(hostile),/Invalid continuation/);
const endless=await compileV3({events:{tick:[{op:'while',condition:true,body:[{op:'change',scope:'local',name:'n',value:1}]}]}});
const budgeted=new V3Runtime({invoke(){throw Error('unexpected host call');}});
budgeted.register('loop',endless);budgeted.start('loop',1,'tick');budgeted.start('loop',2,'tick');
budgeted.resume(0,8);assert.equal(budgeted.state.get(JSON.stringify(['local',1,'n','integer'])),4n);
assert.equal(budgeted.state.has(JSON.stringify(['local',2,'n','integer'])),false);
budgeted.resume(1,8);assert.equal(budgeted.state.get(JSON.stringify(['local',2,'n','integer'])),4n);
console.log('V3 checks passed: AssemblyScript compilation, Blockly round trip, class gate, host calls, waits, save/restore, scalar state and global execution budget.');

// A procedure's parameters survive a wait; early return ends only the procedure.
const procedure={routines:{apply:{params:['number','label'],paramTypes:['real','string'],body:[
  {op:'wait',ticks:1},
  {op:'set',scope:'global_real',name:'value',value:{param:'number'}},
  {op:'set',scope:'global_string',name:'label',value:{param:'label'}},
  {op:'return'},
  {op:'set',scope:'global',name:'bad',value:1}
]}},events:{tick:[{op:'call',name:'apply',args:[{real:1.5},'saved']},{op:'set',scope:'global',name:'after',value:1}]}};
const procedureArtifact=await compileV3(procedure);
const makeProcedure=()=>{const r=new V3Runtime({invoke(){throw Error('unexpected engine call');}});r.register('procedure',procedureArtifact);return r;};
const p=makeProcedure();p.start('procedure',1,'tick');p.resume(0);
const savedProcedure=p.save(),pr=makeProcedure();pr.restore(savedProcedure);pr.resume(1);
assert.equal(pr.state.get(JSON.stringify(['global',0,'value','real'])),1.5);
assert.equal(pr.state.get(JSON.stringify(['global',0,'label','string'])),'saved');
assert.equal(pr.state.get(JSON.stringify(['global',0,'after','integer'])),1n);
assert.equal(pr.state.has(JSON.stringify(['global',0,'bad','integer'])),false);
console.log('Typed suspended procedure check passed.');

// Bindings and match payloads are frame-owned, including across suspension.
const advanced={types:{Result:{kind:'enum',members:{Ok:['integer'],Empty:[]}}},events:{tick:[
  {op:'let',name:'base',value:7},
  {op:'let',name:'result',value:{variant:['Result','Ok'],args:[{param:'base'}]}},
  {op:'match',subject:{param:'result'},arms:[
    {patterns:[{variant:['Result','Empty'],args:[]}],body:[{op:'set',scope:'global',name:'bad',value:1}]},
    {patterns:[{variant:['Result','Ok'],args:[{param:'n'}]}],body:[
      {op:'for_range',name:'i',first:3,last:1,step:-1,body:[
        {op:'wait',ticks:1},
        {op:'change',scope:'global',name:'sum',value:{calc:'add',left:{param:'n'},right:{param:'i'}}}
      ]}
    ]},
    {patterns:null,body:[]}
  ]}
]}};
assert.deepEqual(parseV3(formatV3(advanced),{original:advanced}).events,advanced.events);
const advancedArtifact=await compileV3(advanced);
const makeAdvanced=()=>{const r=new V3Runtime({invoke(){throw Error('Unexpected host call');}});r.register('advanced',advancedArtifact);return r;};
const ar=makeAdvanced();ar.start('advanced',1,'tick');ar.resume(0);
const ar2=makeAdvanced();ar2.restore(ar.save());for(let i=1;i<=4;i++)ar2.resume(i);
assert.equal(ar2.frames.size,0);
assert.equal(ar2.state.get(JSON.stringify(['global',0,'sum','integer'])),27n);
assert.equal(ar2.state.has(JSON.stringify(['global',0,'bad','integer'])),false);
console.log('V3 lexical binding, enum payload, match, descending range, and resume checks passed.');

const moduleFields={collections:{types:{Scoring:{value:{type:'integer',default:4},ratio:{type:'real',default:{real:1.5}},label:{type:'string',default:'ready'}}},inventories:{},arrays:{}}};
assert.deepEqual(JSON.parse(JSON.stringify(parseV3(formatV3(moduleFields,'Scoring'),{moduleName:'Scoring'}).collections)),moduleFields.collections);
const iterators={events:{tick:[{op:'for_entity',by:'players',body:[{op:'set',scope:'global',name:'player',value:{selectedEntity:true}}]},
  {op:'for_contact',body:[{op:'set',scope:'global',name:'touch',value:{contact:true}}]}]}};
assert.deepEqual(parseV3(formatV3(iterators)).events,iterators.events);
assert(WebAssembly.validate((await compileV3(iterators)).wasm));
console.log('Module field and entity iterator source/compile checks passed.');

// Recursion and value-function statement bodies are outside the V3 subset.
for(const source of [
  'const f = (n:i64):i64 => f(n);',
  'const f = (n:i64):i64 => g(n); const g = (n:i64):i64 => f(n);',
  'function f(n:i64):void { f(n); }'
])assert.throws(()=>parseV3(source),/recursion/i);
assert.throws(()=>parseV3('function f(n:i64):i64 {return n;}'),/arrow/i);
const {encodeScriptSource,decodeScriptSource,assemblyMetadata}=await import('../src/script-source.mjs');
const authored='\n// Exact author formatting\nconst double = (n:i64):i64 => n*2;\nexport function on_tick(): void {\n  gw.set_global("x",  double(21));\n}';
const path='scripts/game.as';
const document=encodeScriptSource(path,{...parseV3(authored),v3Source:authored,layout:{one:{x:12,y:34}}});
const metadata=assemblyMetadata(path,{...parseV3(authored),layout:{one:{x:12,y:34}}});
const authoredUnit=decodeScriptSource(path,document,metadata);
assert(!document.includes("@gw-"));
assert.deepEqual(authoredUnit.layout,{one:{x:12,y:34}});
assert.equal(authoredUnit.routines.double.returnType,'integer');
assert.equal(decodeScriptSource(path,document.replace('double(21)','double(20)'),metadata).events.tick[0].value.args[0],20);
const authoredMap=lowerV3(authoredUnit,{owner:'game'}).manifest.events.tick.debug;
assert.deepEqual(authoredMap,[{file:path,line:5,text:'gw.set_global("x",  double(21));',op:'set'}]);
const a=await compileV3(authoredUnit);
const arrowRuntime=new V3Runtime({invoke(){}});arrowRuntime.register('arrow',a);arrowRuntime.start('arrow',1,'tick');arrowRuntime.resume(0);
assert.equal(arrowRuntime.state.get(JSON.stringify(['global',0,'x','integer'])),42n);
console.log('Arrow functions, recursion rejection, AssemblyScript storage and exact source locations passed.');
const {convertV2}=await import('../src/v3/migrate.mjs');
const oldFiles=new Map([['project.json',Buffer.from(JSON.stringify({name:'Legacy',gameScript:'scripts/game.ws',rooms:{},sprites:{}}))],['scripts/game.ws',Buffer.from('object Item\n  value: integer = 3\nend\ninventory bag: Item\non init\n  global.x = 42\nend\n')],['assets/keep.bin',Buffer.from([1,2,3])]]);
const migrated=await convertV2({list:async()=>[...oldFiles.keys()],read:async(path,encoding)=>{if(!oldFiles.has(path))throw Object.assign(Error('missing'),{code:'ENOENT'});return encoding?oldFiles.get(path).toString(encoding):oldFiles.get(path);}});
assert.equal(JSON.parse(Buffer.from(migrated.get('project.json'))).scriptRuntime,'v3');
assert(migrated.has('scripts/modules/Item.as'));
assert(!migrated.has('scripts/game.ws'));
assert(oldFiles.has('scripts/game.ws'));
assert.deepEqual(migrated.get('assets/keep.bin'),oldFiles.get('assets/keep.bin'));
console.log('V2 project conversion, module promotion, assets and original preservation passed.');
// Studio's migration protocol uses browser byte arrays, not Node Buffers.
const {upgradeProjectFiles,migrateArchive}=await import('../src/v3/migrate.mjs');
const {zipSync,unzipSync}=await import('fflate');
const browserFiles=[...oldFiles].map(([path,bytes])=>[path,new Uint8Array(bytes)]);
const upgrade=await upgradeProjectFiles(browserFiles);
assert.equal(upgrade.converted,true);
assert.equal((await upgradeProjectFiles(upgrade.files)).converted,false);
assert.deepEqual(new Map(upgrade.files).get('assets/keep.bin'),new Uint8Array([1,2,3]));
const convertedArchive=unzipSync(await migrateArchive(zipSync(Object.fromEntries(browserFiles))));
assert.equal(JSON.parse(new TextDecoder().decode(convertedArchive['project.json'])).scriptRuntime,'v3');
assert.equal(decodeScriptSource('scripts/game.as',convertedArchive['scripts/game.as'],convertedArchive['scripts/game.as.meta.json']).events.init[0].value,42);
assert(!Object.hasOwn(convertedArchive,'scripts/game.ws'));
await assert.rejects(upgradeProjectFiles([['project.json',new TextEncoder().encode('{"scriptRuntime":"v4"}')]]),/Unsupported/);
console.log('Studio browser byte conversion, archive IPC, idempotence and future version rejection passed.');
// Transitional V3 comment files are upgraded without trusting their cached tree.
const oldV3=new TextEncoder().encode('export function on_tick(): void { gw.set_global("x", 9); }\n// @gw-config {"declarations":{"globals":{"x":0}}}\n// @gw-layout {"a":{"x":1,"y":2}}\n// @gw-cache {"version":1,"fingerprint":"stale","tree":{}}\n');
const oldV3Files=[['project.json',new TextEncoder().encode('{"scriptRuntime":"v3"}')],['scripts/game.as',oldV3]];
const upgradedV3=await upgradeProjectFiles(oldV3Files);
assert(upgradedV3.converted);
const migratedV3=new Map(upgradedV3.files);
assert(!new TextDecoder().decode(migratedV3.get('scripts/game.as')).includes('@gw-'));
const reparsed=decodeScriptSource('scripts/game.as',migratedV3.get('scripts/game.as'),migratedV3.get('scripts/game.as.meta.json'));
assert.equal(reparsed.events.tick[0].value,9);
assert.equal(reparsed.declarations.globals.x,0);
assert.deepEqual(reparsed.layout,{a:{x:1,y:2}});
assert.equal((await upgradeProjectFiles(upgradedV3.files)).converted,false);
console.log('Legacy V3 comment migration and source-authoritative parsing passed.');
