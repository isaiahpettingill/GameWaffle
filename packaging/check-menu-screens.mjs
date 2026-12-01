import assert from 'node:assert/strict';
import {readFile} from 'node:fs/promises';
import {compileProject} from '../src/compiler.mjs';
import {decodeCbor} from '../src/cartridge.mjs';
import {decodeFrame} from '../src/frame.mjs';
import {pack} from '../src/pack.mjs';
import {formatScript,parseScript} from '../src/wafflescript.mjs';
import {Runtime,initSync} from '../web-built/runtime/runtime.js';

initSync({module:await readFile('web-built/runtime/runtime_bg.wasm')});
const source=`menu_screen title = "Mountain", "Play", "Guide"
menu_screen guide = "How to play", "Back"
on game startup
  init_properties
    property startup_menu = "title"
  end
end
on menu_selected
  if entity.menu_id == "title" and entity.menu_choice == 2
    show_menu("guide")
  elif entity.menu_id == "guide"
    show_menu("title")
  end
end
`;
const game=parseScript(source);
assert.deepEqual(parseScript(formatScript(game)),game);
const project={name:'Menu screens',start:'one',rooms:{one:{cols:16,rows:12,entities:[],layers:[]}}};
const compile=unit=>compileProject('demo',{project,scripts:new Map([['game',unit]])});
const compiled=await compile(game);
assert.equal(compiled.runtimeAbi,29);
const cart=pack(compiled);
let runtime=Runtime.from_cartridge(cart);
const frame=()=>decodeFrame(runtime.snapshot());
assert.equal(frame().menu.fullScreen,true);
assert.equal(frame().menu.title,'Mountain');
const tick=frame().tick;
runtime.advance_buttons(0,20);
assert.equal(frame().tick,tick,'Menu screens pause the world');
runtime.advance_buttons(2,1);
assert.equal(frame().menu.selected,1);
runtime.advance_buttons(128,1);
assert.equal(frame().menu.title,'How to play');
const save=runtime.save_game();runtime.free();
runtime=Runtime.from_cartridge(cart);
runtime.load_game(save);
assert.equal(frame().menu.title,'How to play');
runtime.advance_buttons(16,1);
assert.equal(frame().menu.title,'Mountain');
runtime.advance_buttons(32,1);
assert.equal(frame().menu.title,'Mountain','Back does not accidentally expose gameplay');
runtime.advance_buttons(128,1);
assert.equal(frame().menu,null);
assert.equal(decodeCbor(runtime.inspect_actor(0)).globals instanceof Object,true);
runtime.free();
const preview=Runtime.from_cartridge_with_controllers(cart,'one',1);
assert.equal(decodeFrame(preview.snapshot()).menu,null,'Room playtest bypasses the startup screen');
preview.free();
await assert.rejects(compile(parseScript(source.replace('menu_screen title','menu title'))),/Choose a full-screen menu/);
console.log('Passed startup menu screens, frozen gameplay, START selection, save restoration, and Room playtest');
