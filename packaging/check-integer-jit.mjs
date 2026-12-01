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
assert.equal(guarded.jit_executions(),1,'A taken jump rejects the trace');
assert.equal(decodeSave(guarded.save_game()).globals.branch,'2');
guarded.free();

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
console.log('Passed integer JIT/AOT, guarded branch parity, exact overflow fallback, and fuel-limited save/resume');
