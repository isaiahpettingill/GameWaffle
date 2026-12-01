import assert from 'node:assert/strict';
import {readFile} from 'node:fs/promises';
import {compileProject} from '../src/compiler.mjs';
import {pack} from '../src/pack.mjs';
import {decodeCbor,readCartridgeCard} from '../src/cartridge.mjs';
import {decodeFrame,decodeWireFrame} from '../src/frame.mjs';
import {Runtime,initSync} from '../web-built/runtime/runtime.js';

initSync({module:await readFile('web-built/runtime/runtime_bg.wasm')});
const compiled=await compileProject('examples/climb-ducky-climb');
const hiddenDuck=compiled.sprites.duck.clips.Hidden.frames[0].image;
const hiddenPlatform=compiled.sprites.terrain.clips.hidden.frames[0].image;
const noTitleFlash=({actors})=>actors.every(actor=>actor.name==='Ducky'?actor.image===hiddenDuck:
  !actor.name?.startsWith('Platform ')||actor.image===hiddenPlatform);
const cart=pack(compiled);
assert.ok(readCartridgeCard(cart).runtimeAbi<=23,'Keep the example playable in the released v0.3.0 player');
let engine=Runtime.from_cartridge(cart);
const globals=()=>decodeCbor(engine.inspect_actor(0)).globals;
const at=key=>Number(globals()[key]??0);
function step(mask=0){
  const frame=decodeWireFrame(engine.step_buttons(mask));
  assert.deepEqual(frame.events.filter(event=>event.kind==='script_error'),[]);
  return frame;
}
function wait(ticks,mask=0){let frame;for(let i=0;i<ticks;i++)frame=step(mask);return frame;}
const title=decodeFrame(engine.snapshot());
assert.ok(noTitleFlash(title),'Initial snapshot must hide gameplay sprites before scripts execute');
for(let tick=0;tick<130;tick++){
  step();
  assert.ok(noTitleFlash(decodeFrame(engine.snapshot())),'Gameplay sprites must not flash while the title is showing');
}
assert.match(decodeWireFrame(engine.snapshot()).hudText.one.value,/START TIMED CLIMB/);
const steady=Runtime.from_cartridge(cart);
steady.advance_buttons(0,130);
steady.advance_buttons(128,1);
let visible;
for(let tick=0;tick<120;tick++){
  const next=decodeFrame(steady.step_buttons(0));
  const ledges=next.actors.filter(actor=>actor.name?.startsWith('Platform ')).map(actor=>actor.image);
  assert.ok(ledges.length>=4,'Stable ground view must show its platforms on every frame');
  assert.ok(ledges.every(image=>image.startsWith('sprite/terrain/')));
  if(visible)assert.deepEqual(ledges,visible,'Resting ledges cannot blink or change art');
  visible=ledges;
}
steady.free();
const trace=await readFile(new URL('fixtures/climb-ducky-summit.txt',import.meta.url),'utf8');
const visited=new Set();
const remap=[3,2,0,1,4,5,6,7]; // Game Boy to GameWaffle button order
let wingbeats=0,previous=0,frame;
for(const token of trace.split(/\r?\n/).filter(line=>!line.startsWith('#')).join(' ').trim().split(/\s+/)){
  const [raw,count]=token.split(':'),mask=parseInt(raw,16);
  if(mask&32&&!(previous&32))wingbeats++;
  previous=mask;
  const input=remap.reduce((bits,next,bit)=>bits|((mask>>bit&1)<<next),0);
  for(let i=0;i<Number(count);i++){
    frame=step(input);
    const state=globals();
    assert.equal(Number(state.tumble??0),0,'Summit route should not tumble');
    if(Number(state.ground??0)>=0)visited.add(Number(state.ground??0));
  }
}
assert.equal(wingbeats,3);
assert.deepEqual([...visited],Array.from({length:113},(_,i)=>i));
assert.equal(at('camp'),7);
assert.equal(at('mode'),4);
assert.match(frame.hudText.one.value,/SUMMIT!/);
assert.equal(at('best_ticks'),3917);

// Restore the same progress in a new player and continue from the highest camp.
const saved=engine.save_game();engine.free();engine=Runtime.from_cartridge(cart);
engine.load_game(saved);
assert.equal(at('best_ticks'),3917);
step(128);wait(2);step(128);wait(2);
assert.equal(at('ground'),98);
const elapsed=at('run_ticks');
step(128);wait(30);
assert.equal(at('run_ticks'),elapsed);
step(64);wait(2);
assert.equal(at('mode'),2);
assert.equal(at('ground'),98);
engine.free();

engine=Runtime.from_cartridge(cart);
engine.set_seed(1);
wait(130);step(64);
let hard=wait(14);
assert.equal(at('hard_last'),12);
assert.ok(decodeFrame(engine.snapshot()).actors.some(actor=>actor.name?.startsWith('Platform ')),'Hard mode draws its generated terrain');
const hardRoute=()=>decodeCbor(engine.save_game().subarray(6)).collections.arrays;
const hardIndex=index=>113+index%40;
for(let target=1;target<=50;target++){
  const {ledge_detail,ledge_height}=hardRoute();
  const row=ledge_detail[hardIndex(target)].Integer;
  const rise=ledge_height[hardIndex(target)].Integer-ledge_height[hardIndex(target-1)].Integer;
  let landed=0;
  for(let tick=0;tick<65&&landed<4;tick++){
    const {frame,x16,vx}=globals();
    const wave=Math.floor((Number(frame)+1+(row>>16&255))/2)%64;
    const drift=(row>>13&7)===3?Math.floor(Math.min(wave,63-wave)/2)-8:0;
    const center=(row&255)+(row>>8&31)*4+drift;
    const error=center*16-Number(x16??0)-2*Number(vx??0);
    step((error>18?8:error< -18?4:0)|(tick===0?16:tick===20&&rise>42?32:0));
    landed=at('ground')===target?landed+1:0;
  }
  assert.equal(landed,4,`Hard mode must reach generated ledge ${target}`);
}
assert.ok(at('hard_last')>40,'The generator has wrapped its 40-slot ring');
assert.equal(hardRoute().ledge_height.length,153,'The course uses bounded storage');
hard=wait(900);
assert.equal(at('mode'),4,'Hard mode ends when the rising camera passes the duck');
assert.match(hard.hudText.two.value,/BEST\s+[1-9]\d*M/);
assert.equal(at('best_height'),at('hard_height'));
step(64);wait(2);
assert.equal(at('mode'),2);
assert.equal(at('hard_height'),0);
engine.free();
console.log('Passed all 112 Timed jumps, camp and record save/restore, and 50 generated Hard jumps with slot reuse');
