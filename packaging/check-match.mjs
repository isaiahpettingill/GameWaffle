import assert from 'node:assert/strict';
import {readFile} from 'node:fs/promises';
import {decodeCbor} from '../src/cartridge.mjs';
import {compileProject} from '../src/compiler.mjs';
import {pack} from '../src/pack.mjs';
import {compileScript} from '../src/script.mjs';
import {formatMatchPatterns,formatScript,parseMatchPatterns,parseScript} from '../src/wafflescript.mjs';
import {Runtime,initSync} from '../web-built/runtime/runtime.js';

const source=`const FIRST = 11

on tick
  match (math.random_integer(1, 2) + 10) {
    0 => { global.pick = 1 },
    const.FIRST | 12 => { global.pick = 2 },
    12 => { global.pick = 3 },
    _ => { global.pick = 4 },
  }
  global.next = math.random_integer(1, 99999)
  match ("ice" + " cold") {
    "rock" => { global.string = 1 },
    "ice cold" => {
      match false {
        true => { global.string = 2 },
        false => { global.string = 3 },
      }
    },
    _ => { global.string = 4 },
  }
  match 3.0 {
    1.0 | 2.0 => { global.real = 1 },
    _ => { global.real = 2 },
  }
  repeat 4
    change local.index by 1
    match local.index {
      1 => { continue },
      3 => { break },
    }
    change global.loop_count by 1
  end
end
`;
const script=parseScript(source);
assert.deepEqual(parseScript(formatScript(script)),script);
assert.deepEqual(parseMatchPatterns('"a|b" | "_"'),['a|b','_']);
assert.equal(formatMatchPatterns(parseMatchPatterns(' _ ')),'_');
assert.throws(()=>parseMatchPatterns('1 + 2'),/Use a literal or a const/);
assert.throws(()=>parseMatchPatterns('_ | 5'),/Separate match patterns/);
assert.throws(()=>parseScript('on start\n  match 1 {\n    _ => {},\n    2 => {}\n  }\nend'),/wildcard arm must come last/);
assert.throws(()=>compileScript(parseScript('on start\n  match 1 {\n    "1" => {}\n  }\nend')),/same type/);
assert.doesNotThrow(()=>compileScript(parseScript('proc match(x)\n  global.result = x\nend\non start\n  match(2)\nend')));

initSync({module:await readFile('web-built/runtime/runtime_bg.wasm')});
const project={name:'Match',start:'one',rooms:{one:{cols:16,rows:12,entities:[],layers:[]}}};
const compile=unit=>compileProject('demo',{project,scripts:new Map([['game',unit]])});
const baseline=await compile(parseScript(`on tick
  local.discard = math.random_integer(1, 2)
  global.next = math.random_integer(1, 99999)
end`));
const compiled=await compile(script);
assert.equal(compiled.runtimeAbi,baseline.runtimeAbi,'Match alone does not require new opcodes');
for(const seed of [1,2,2183,47583]){
  const start=cart=>Runtime.from_cartridge_seeded(cart,undefined,1,undefined,640,480,seed);
  const expected=start(pack(baseline)),actual=start(pack(compiled));
  for(const engine of [expected,actual])engine.advance_buttons(0,1);
  const globals=engine=>decodeCbor(engine.inspect_actor(0)).globals;
  assert.deepEqual(globals(actual),{pick:'2',next:globals(expected).next,string:'3',real:'2',loop_count:'1'});
  expected.free();actual.free();
}
console.log('Passed match formatting, first-match arms, wildcard, value types, nested control flow, and single evaluation');
