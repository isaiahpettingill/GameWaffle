import assert from 'node:assert/strict';
import {readFile} from 'node:fs/promises';
import {compileProject} from '../src/compiler.mjs';
import {pack} from '../src/pack.mjs';
import {decodeSave} from '../src/save.mjs';
import {parseScript} from '../src/wafflescript.mjs';
import {Runtime,compile_aot_scripts,initSync} from '../web-built/runtime/runtime.js';

initSync({module:await readFile('web-built/runtime/runtime_bg.wasm')});
const project={name:'Integer JIT parity',start:'one',rooms:{one:{cols:16,rows:12,entities:[],layers:[]}}};
const build=async source=>pack(await compileProject('demo',{project,scripts:new Map([['game',parseScript(source)]])}));
const math='(((global.base * 2 + 7) ^ 9) - 8) | 4';
const bytes=await build(`global base = 8
on tick
  if button.a
    global.base = 1
  else
    global.base = 8
  end
  if (${math}) > 5
    change global.true_count by 1
  else
    change global.false_count by 1
  end
  repeat 140
    global.total = ((${math}) & 127) + 6
  end
end`);
const aot=compile_aot_scripts(bytes);
assert.ok(aot.length>70);
assert.deepEqual(aot,compile_aot_scripts(bytes),'Integer companions are deterministic');
const open=(cart,companion)=>Runtime.from_cartridge_with_aot(cart,companion,undefined,undefined,640,480);
const fast=open(bytes,aot), plain=Runtime.from_cartridge(bytes), slow=Runtime.from_cartridge(bytes), debug=open(bytes,aot);
slow.set_jit_enabled(false);
globalThis.waffleBreak=()=>false;
debug.enable_debug();
const step=buttons=>{
  for(const runtime of [fast,plain,slow,debug])runtime.advance_buttons(buttons,1);
  assert.deepEqual(fast.save_game(),slow.save_game());
  assert.deepEqual(plain.save_game(),slow.save_game());
  assert.deepEqual(debug.save_game(),slow.save_game());
};
step(0);
const checkpoint=slow.save_game();
assert.ok(decodeSave(checkpoint).scene.actors.find(actor=>actor.id===0).tick_script,'Save in a fuel-limited repeat');
fast.load_game(checkpoint);
assert.deepEqual(fast.save_game(),checkpoint);
for(let i=0;i<24;i++)step(i<12?0:16);
assert.ok(fast.jit_executions()>0);
assert.ok(plain.jit_executions()>0);
assert.equal(slow.jit_executions(),0);
assert.equal(debug.jit_executions(),0);
const {globals}=decodeSave(fast.save_game());
assert.ok(Number(globals.true_count)>0);
assert.ok(Number(globals.false_count)>0);
for(const runtime of [fast,plain,slow,debug])runtime.free();

const branch=await build(`global base = 8
on tick
  if button.a
    global.base = 1
  end
  if (${math}) > 5
    global.branch = 1
  else
    global.branch = 2
  end
end`);
const guarded=open(branch,compile_aot_scripts(branch));
guarded.advance_buttons(0,1);
assert.equal(guarded.jit_executions(),1,'Compile the fallthrough branch');
assert.equal(decodeSave(guarded.save_game()).globals.branch,'1');
guarded.advance_buttons(16,1);
assert.equal(guarded.jit_executions(),2,'The taken terminal branch also commits');
assert.equal(decodeSave(guarded.save_game()).globals.branch,'2');
guarded.free();

const loop=await build(`global base = 8
on tick
  repeat 20
    global.total = ${math}
  end
end`);
const repeated=open(loop,compile_aot_scripts(loop));
repeated.advance_buttons(0,1);
assert.ok(repeated.jit_executions()>=20,'The loop backedge must reach a compiled entry on every iteration');
repeated.free();

for(const [base,expression,expected] of [
  ['(1 << 63) - 1','((global.base + 1) - 1) ^ 0 ^ 0','9223372036854775807'],
  ['0 - (1 << 63)','((global.base - 1) + 1) ^ 0 ^ 0','-9223372036854775808'],
  ['(1 << 62)','((global.base * 2) - 1) ^ 0 ^ 0','9223372036854775807'],
  ['(1 << 80)','((global.base + 7) - 7) ^ 0 ^ 0','1208925819614629174706176'],
]){
  const cart=await build(`on init\n  global.base = ${base}\nend\non tick\n  global.result = ${expression}\nend`);
  const module=compile_aot_scripts(cart);
  assert.ok(module.length>70,'Include the integer candidate in AOT');
  const runtime=open(cart,module);
  runtime.advance_buttons(0,1);
  assert.equal(runtime.jit_executions(),0,'Unsafe conversion or overflow must fall back');
  assert.equal(decodeSave(runtime.save_game()).globals.result,expected);
  runtime.free();
}
// Each calculation reads actor state, input, and shared state inside one
// compiled region; the integer ops alone between those reads are too short.
const demo=JSON.parse(await readFile('demo/project.json','utf8'));
const actorScripts=new Map(Object.keys(demo.sprites).map(id=>[id,{events:{}}]));
actorScripts.set('maker',parseScript(`on start
  local.limit = 20
end
on tick
  if (pressed.a or released.a) and (entity.id + global.bonus - local.limit + local.limit + global.bonus) > 0
    change global.edges by 1
  end
  if (entity.id + local.limit - global.bonus + global.bonus - local.limit) > 0 and action.a
    change global.held by 1
  end
end`));
actorScripts.set('game',parseScript(`global bonus = 4`));
const actorCart=pack(await compileProject('demo',{project:demo,scripts:actorScripts}));
const actorJit=open(actorCart,compile_aot_scripts(actorCart)), actorVM=Runtime.from_cartridge(actorCart);
actorVM.set_jit_enabled(false);
for(const input of [0,16,16,0,0,16,0]){
  actorJit.advance_buttons(input,1);
  actorVM.advance_buttons(input,1);
  assert.deepEqual(actorJit.save_game(),actorVM.save_game());
}
const actorSave=decodeSave(actorJit.save_game());
assert.equal(actorSave.globals.edges,'4');
assert.equal(actorSave.globals.held,'3');
assert.ok(actorJit.jit_executions()>=7,'Compile regions that use input, actor ID, and variables');
actorJit.free();actorVM.free();
console.log('Passed integer JIT/AOT, native branch and reporter parity, exact overflow fallback, and fuel-limited save/resume');
