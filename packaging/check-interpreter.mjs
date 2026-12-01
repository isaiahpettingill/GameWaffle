import assert from 'node:assert/strict';
import {readFile} from 'node:fs/promises';
import {resolve} from 'node:path';
import {pathToFileURL} from 'node:url';
import {decodeCbor} from '../src/cartridge.mjs';
import {compileProject} from '../src/compiler.mjs';
import {pack} from '../src/pack.mjs';
import {decodeSave} from '../src/save.mjs';
import {parseScript} from '../src/wafflescript.mjs';

const longKey='查看'.repeat(20);
const sources=new Map([
  ['game',parseScript(`on init
    global.count = 9
    flag.z = true
    flag.a = true
  end
  on tick
    if global.count > 0
      change global.count by -1
    end
    if global.wide == (1 << 63)
      flag.z = false
    end
  end`)],
  ['maker',parseScript(`on start
    local.count = 5
    set_entity_real(entity.id, "angle", 1.25)
    global_real.before = local_real.angle
    local_string.title = "duck"
    local_bool.ready = true
    set_entity_integer(entity.id, "dynamic", 17)
    set_entity_real(entity.id, "lével", 3.5)
    set_entity_string(entity.id, "${longKey}", "stored")
    ${Array.from({length:68},(_,i)=>`local.extra${i} = ${i+1}`).join('\n    ')}
  end
  on tick
    if button.a
      change global.held by 1
    end
    if pressed.a
      change global.pressed by 1
    end
    if released.a
      change global.released by 1
    end
    if local_bool.ready and local_string.title == "duck"
      repeat 135
        if local.count > 0
          change local.count by -1
        else
          change local.count by 1
        end
      end
    end
    if local_real.angle <= 2.0
      global.wide = math.trunc(9223372036854775808.0)
      global.minimum = math.trunc(-9223372036854775808.0)
    end
    global.result = local.extra67 + entity.integer(entity.id, "dynamic")
    global_real.level = entity.real(entity.id, "lével")
    global_string.long = entity.string(entity.id, "${longKey}")
    change global.wide by -1
    change global.wide by 1
  end`)],
]);
const project=JSON.parse(await readFile('demo/project.json','utf8'));
for(const sprite of Object.keys(project.sprites))if(!sources.has(sprite))sources.set(sprite,{events:{}});
const cart=pack(await compileProject('demo',{project,scripts:sources}));

async function loader(path){
  const folder=resolve(path);
  const {Runtime,initSync}=await import(pathToFileURL(resolve(folder,'runtime.js')));
  initSync({module:await readFile(resolve(folder,'runtime_bg.wasm'))});
  return ()=>{
    const runtime=Runtime.from_cartridge(cart);
    runtime.set_jit_enabled(false);
    return runtime;
  };
}
const create=await loader(process.argv[2]??'web-built/runtime');
const baseline=process.argv[3]?await loader(process.argv[3]):create;
const fast=create(), debug=create(), reference=baseline();
let debugSteps=0;
globalThis.waffleBreak=()=>{ debugSteps++; return false; };
debug.enable_debug();
for(const runtime of [fast,debug,reference])runtime.advance_buttons(16,1);
const checkpoint=reference.save_game();
const initial=decodeSave(checkpoint);
assert.deepEqual(initial.flags,['a','z']);
assert.equal(initial.globals.count,'8');
const maker=initial.scene.actors.find(actor=>actor.sprite==='maker');
assert.equal(maker.locals.dynamic,'17');
assert.equal(maker.locals['real.angle'],'1.25');
assert.equal(maker.locals['text.title'],'duck');
assert.equal(maker.locals['bool.ready'],'1');
assert.ok(maker.tick_script,'The actor must suspend within the repeat loop');
assert.deepEqual(fast.save_game(),checkpoint,'Save must match the baseline at a suspended window');
assert.deepEqual(debug.save_game(),checkpoint,'Single stepping must match fused handlers');
const loaded=create();
loaded.load_game(checkpoint);
for(const buttons of [16,0,0,16,0,16,16,0,0,16,0,0,0,0,0]){
  for(const runtime of [fast,debug,reference,loaded])runtime.advance_buttons(buttons,1);
  assert.deepEqual(fast.save_game(),reference.save_game());
  assert.deepEqual(debug.save_game(),fast.save_game());
  assert.deepEqual(loaded.save_game(),fast.save_game());
}
assert.ok(debugSteps>1024);
const {globals,flags}=decodeCbor(fast.inspect_actor(0));
assert.equal(globals.count,undefined,'A zero variable is absent');
assert.equal(globals.wide,'9223372036854775808');
assert.equal(globals.minimum,'-9223372036854775808');
for(const input of ['held','pressed','released'])assert.ok(Number(globals[input])>0,`Read ${input} input`);
assert.equal(globals.result,'85','Read both sparse and script-created fields');
assert.equal(globals['real.level'],'3.5');
assert.equal(globals['text.long'],'stored');
assert.deepEqual(flags,{a:'1'});
for(const runtime of [fast,debug,reference,loaded])runtime.free();
console.log('Passed indexed and sparse variables, input and comparison branches, overflow, single steps, and cross-runtime save/resume');
