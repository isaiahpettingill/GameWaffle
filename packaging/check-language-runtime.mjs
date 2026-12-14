import assert from 'node:assert/strict';
import {readFile} from 'node:fs/promises';
import {compileProject} from '../src/compiler.mjs';
import {decodeCbor} from '../src/cartridge.mjs';
import {decodeFrame} from '../src/frame.mjs';
import {pack} from '../src/pack.mjs';
import {formatScript,parseScript} from '../src/wafflescript.mjs';
import {Runtime,compile_aot_scripts,initSync} from '../web-built/runtime/runtime.js';
import {projectStore} from '../src/project-store.mjs';

initSync({module:await readFile('web-built/runtime/runtime_bg.wasm')});
const project={name:'Language runtime',start:'one',rooms:{one:{cols:16,rows:12,entities:[],layers:[]}}};
const compile=source=>compileProject('demo',{project,scripts:new Map([['game',parseScript(source)]])});
const run=compiled=>Runtime.from_cartridge(pack(compiled));
const globals=runtime=>decodeCbor(runtime.inspect_actor(0)).globals;
const counterModule=`proc add(line: string)
  change static.calls by 1
  static_string.last_line = line
  static_bool.started = true
  change static_real.elapsed by 0.5
end
def calls()
  return static.calls
end
def latest()
  return static_string.last_line
end
def started()
  return static_bool.started
end
def elapsed()
  return static_real.elapsed
end
`;
const baseStore=await projectStore('demo');
const moduleStore={...baseStore,read:(path,encoding)=>/^scripts\/modules\/(intro|other)\.ws$/.test(path)
  ? Promise.resolve(encoding?counterModule:Buffer.from(counterModule)) : baseStore.read(path,encoding)};
const staticGame=parseScript(`use intro
use other
on init
  static.calls = 7
  intro.add("first")
  other.add("separate")
end
on tick
  global.game_calls = static.calls
  global.other_calls = other.calls()
end
`);
const staticRoom=parseScript(`use intro
on tick
  change static.calls by 1
  static_string.last_line = "from room"
  intro.add(static_string.last_line)
  global.room_calls = static.calls
  global.calls = intro.calls()
  global_string.line = intro.latest()
  global_bool.started = intro.started()
  global_real.elapsed = intro.elapsed()
end
`);
assert.deepEqual(parseScript(formatScript(staticRoom)),staticRoom);
const staticCart=await compileProject('demo',{project,store:moduleStore,scripts:new Map([['game',staticGame],['room:one',staticRoom]])});
const staticRun=run(staticCart);
try{
  staticRun.advance_buttons(0,1);
  const once=globals(staticRun);
  assert.equal(once.calls,'2');
  assert.equal(once.game_calls,'7');
  assert.equal(once.room_calls,'1');
  assert.equal(once.other_calls,'1');
  assert.equal(once['text.line'],'from room');
  assert.equal(once['bool.started'],'1');
  assert.equal(once['real.elapsed'],'1');
  const save=staticRun.save_game();
  staticRun.advance_buttons(0,1);
  assert.equal(globals(staticRun).calls,'3');
  assert.equal(globals(staticRun).room_calls,'2');
  staticRun.load_game(save);
  assert.deepEqual(globals(staticRun),once);
  staticRun.reset();
  staticRun.advance_buttons(0,1);
  assert.deepEqual(globals(staticRun),once);
}finally{staticRun.free();}
console.log('Passed typed static variables shared by module callers and isolated by script');
const source=`enum State { Idle, Moving(integer, real, boolean) }
bitflags Traits { Visible, Jumping, Moving }
on tick
  global.mask = Traits::Visible | Traits::Moving
  global.has = global.mask & Traits::Moving
  global.xor = 0x1f ^ 0b101
  global.not = ~5
  global.wide = (1 << 80) | 7
  global.shift = global.wide >> 80
  global.sign = -5 >> 5
  global.quotient = -17 // 3
  global.legacy = -17 / 3
  let first = State::Moving(global.has, 3.25, true)
  let state = first
  wait(2)
  match state {
    State::Idle => { global.speed = 100 },
    State::Moving(speed, acceleration, active) => {
      if active
        let result = speed + math.to_integer(acceleration)
        global.speed = result
      end
    },
  }
end
`;
assert.deepEqual(parseScript(formatScript(parseScript(source))),parseScript(source));
const compiled=await compile(source);
assert.equal(compiled.runtimeAbi,32);
const engine=run(compiled);
engine.advance_buttons(0,1);
const save=engine.save_game();
engine.free();
const restored=run(compiled);
restored.load_game(save);
restored.advance_buttons(0,2);
assert.deepEqual(globals(restored),{
  mask:'5',has:'4',xor:'26',not:'-6',wide:'1208925819614629174706183',shift:'1',sign:'-1',quotient:'-5',legacy:'-5',speed:'7',
});
restored.free();
await assert.rejects(compile('on tick\n  global.x = 1.0 // 2\nend'),/requires integer operands/);
await assert.rejects(compile('enum S { A(string) }'),/integer, real, or boolean/);
await assert.rejects(compile('enum S { A(integer) }\non tick\n  let s = S::A()\nend'),/takes 1 payload/);
await assert.rejects(compile('enum S { A(integer) }\non tick\n  match S::A(1) {\n    S::A(1) => {}\n  }\nend'),/name or _/);
const masks=await compile('bitflags F { A, B }\non tick\n  global.x = F::B\nend');
assert.ok(masks.runtimeAbi<32,'Named masks alone are compatible with older players');
const unused=await compile('def ignore(value)\n  return 1\nend\non tick\n  global.x = ignore(6 // 2)\nend');
assert.ok(unused.runtimeAbi<32,'Validating an unused argument does not raise the ABI');
const strict=run(await compile('on tick\n  global.x = 1 // 0\nend'));
strict.advance_buttons(0,1);
assert.ok(decodeFrame(strict.snapshot()).events.some(event=>event.message?.includes('Integer division by zero')));
strict.free();

const loopSource=`on a
  global.limit = 5
  for i from 1 to global.limit
    global.limit = 1
    if i == 2 then
      continue
    end
    if i == 3 then
      wait(2)
    end
    change global.total by i
    if i == 4 then
      break
    end
  end
  for outer from 1 to 2
    for inner from 3 to 1 step -1
      if inner == 2 then
        continue
      end
      change global.nested by (outer * 10 + inner)
    end
  end
  for each from 1 to 1
    global.single = each
  end
  for skip from 1 to 10 step 0
    global.unreachable = 1
  end
  for skip from 10 to 1
    global.unreachable = 1
  end
end
`;
assert.deepEqual(parseScript(formatScript(parseScript(loopSource))),parseScript(loopSource));
const loopCart=await compile(loopSource);
assert.equal(loopCart.runtimeAbi,32);
const loops=run(loopCart);
try{
  loops.advance_buttons(16,1);
  assert.equal(globals(loops).total,'1');
  loops.load_game(loops.save_game());
  loops.advance_buttons(0,2);
  const finished=globals(loops);
  assert.equal(finished.total,'8');
  assert.equal(finished.nested,'68');
  assert.equal(finished.single,'1');
  assert.equal(finished.unreachable,undefined);
}finally{loops.free();}
await assert.rejects(compile('on tick\n  for i from 1 to 2.5\n  end\nend'),/For end requires an integer/);
await assert.rejects(compile('on tick\n  for i from 1 to 2\n  end\n  global.count = i\nend'),/Unknown parameter/);

// Six independent real calculations in one region, with contiguous lanes.
const numeric=await compile('on tick\n  global.answer = 1\nend');
const bytes=[];
for(let r=0;r<12;r++)bytes.push(17,r,r,0);
for(let r=0;r<6;r++)bytes.push(13,12+r,0,r,6+r);
for(let r=0;r<6;r++)bytes.push(12,10,r,0,12+r);
numeric.sprites['@game'].program.tick={b:Buffer.from(bytes),k:[],
  n:Array.from({length:6},(_,i)=>'real.result'+i),f:Array.from({length:12},(_,i)=>String(i+.5))};
const numericCart=pack(numeric);
const malformed=await compile('on tick\n  global.x = 1\nend');
malformed.sprites['@game'].program.tick={b:Buffer.from([15,1,0]),n:[],k:[]};
assert.throws(()=>run(malformed),error=>String(error).includes('instruction boundary'));
const aot=Buffer.from(compile_aot_scripts(numericCart));
assert.ok(aot.includes(Buffer.from([0xfd,0xf0,0x01])),'Wasm contains f64x2.add');
const fast=Runtime.from_cartridge(numericCart), slow=Runtime.from_cartridge(numericCart);
slow.set_jit_enabled(false);
for(const runtime of [fast,slow])runtime.advance_buttons(0,1);
assert.ok(fast.jit_executions()>0,'Use the compiled kernel on the first tick');
assert.deepEqual(globals(fast),globals(slow),'SIMD matches interpreter results');
assert.deepEqual(Object.values(globals(fast)),['7','9','11','13','15','17']);
fast.free();slow.free();
console.log('Passed bitwise integer arithmetic, bitflags, typed stack enum save/resume, ABI gating, startup compilation, and SIMD parity');
