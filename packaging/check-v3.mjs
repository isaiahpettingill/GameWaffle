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
assert.deepEqual(parseV3(moduleSource,{moduleName:'Scoring'}).routines.score.body[0].value,module.routines.score.result);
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

// Typed value bodies use a real WASM stack, including mutual recursion.
const recursiveSource=`function factorial(n: i64): i64 {
  if (n <= 1) { return 1; }
  let previous = factorial(n - 1);
  return n * previous;
}
function even(n: i64): bool {
  if (n == 0) { return true; }
  return odd(n - 1);
}
function odd(n: i64): bool {
  if (n == 0) { return false; }
  return even(n - 1);
}
export function on_tick(): void {
  gw.set_global("factorial", factorial(6));
  gw.set_global_bool("even", even(12));
}`;
const recursiveUnit=parseV3(recursiveSource);
const {formatScript,parseScript}=await import('../src/wafflescript.mjs');
const {compileScript}=await import('../src/script.mjs');
const stored=parseScript(formatScript(recursiveUnit));
assert.equal(stored.routines.factorial.returnType,'integer');
assert.equal(stored.routines.factorial.body.length,3);
assert.doesNotThrow(()=>compileScript(stored,{},undefined,{v3:true}));
const recursiveArtifact=await compileV3(stored,{owner:'game',engineBridge:true,registry:{v3:true}});
assert.equal(recursiveArtifact.manifest.warnings.length,3);
const rr=new V3Runtime({invoke(){throw Error('Unexpected host call');}});
rr.register('rec',recursiveArtifact);rr.start('rec',1,'tick');rr.resume(0);
assert.equal(rr.state.get(JSON.stringify(['global',0,'factorial','integer'])),720n);
assert.equal(rr.state.get(JSON.stringify(['global',0,'even','boolean'])),true);
for(const row of recursiveArtifact.manifest.events.tick.debug){
  assert.equal(row.file,'scripts/game.as');assert.equal(row.text,formatV3(stored).split('\n')[row.line-1].trim());
}
assert.throws(()=>lowerV3(parseV3('function invalid(): i64 { gw.wait(1); return 1; }')),/cannot suspend/);
assert.throws(()=>lowerV3(parseV3('function invalid(n: i64): i64 { if (n > 0) { return n; } }')),/every path/);
console.log('V3 typed value functions, recursive warnings, mutual recursion, return-path validation and AssemblyScript source maps passed.');

const proc=parseV3(`function countdown(n:i64):void {
 if(n<=0){return;} gw.change_global("calls",1); countdown(n-1);
} export function on_tick():void {countdown(5);}`);
const procArtifact=await compileV3(proc);
const pp=new V3Runtime({invoke(){}});pp.register('p',procArtifact);pp.start('p',1,'tick');pp.resume(0);
assert.equal(pp.state.get(JSON.stringify(['global',0,'calls','integer'])),5n);
const runaway=await compileV3(parseV3('function f(n:i64):i64 { return f(n+1); } export function on_tick():void {gw.set_global("x",f(0));}'));
const limit=new V3Runtime({invoke(){}});limit.register('r',runaway);limit.start('r',1,'tick');
assert.throws(()=>limit.resume(0),/unreachable/);
const {encodeScriptSource,decodeScriptSource}=await import('../src/script-source.mjs');
const authored='\n// Exact author formatting\nexport function on_tick(): void {\n  gw.set_global("x",  42);\n}';
const authoredUnit=decodeScriptSource('scripts/game.ws',encodeScriptSource('scripts/game.ws',{...parseV3(authored),v3Source:authored}));
const authoredMap=lowerV3(authoredUnit,{owner:'game'}).manifest.events.tick.debug;
assert.deepEqual(authoredMap,[{file:'scripts/game.as',line:4,text:'gw.set_global("x",  42);',op:'set'}]);
authoredUnit.events.tick[0].value=43;
assert.match(lowerV3(authoredUnit,{owner:'game'}).manifest.events.tick.debug[0].text,/43/);
console.log('Recursive procedures, runaway recursion limit, exact AS source preservation and stale-source rejection passed.');
