import {decodeFrame} from '../src/frame.mjs';
import {decodeSave} from '../src/save.mjs';
import assert from 'node:assert/strict';
import {readFile} from 'node:fs/promises';
import {compileProject} from '../src/compiler.mjs';
import {compileScript} from '../src/script.mjs';
import {pack} from '../src/pack.mjs';
import {reporters} from '../src/schema.mjs';
import {formatScript,parseScript,formatScriptValue,parseScriptValue} from '../src/wafflescript.mjs';
import {numericSlot,reporterBlock,readValue,writeValue} from '../ui/logic-blocks.js';
import {createAudio} from '../ui/audio.js';
import {Runtime,initSync} from '../web-built/runtime/runtime.js';

const demo=JSON.parse(await readFile('demo/project.json','utf8'));
const project={name:'Sensing checks',start:'yard',tileSize:24,
  sprites:{hero:{...demo.sprites.maker,width:16,height:16,collider:'box',script:undefined,projectile:undefined,physics:{mode:'sensor'}}},
  tiles:{
    stone:{...demo.tiles.stone,physics:{mode:'static'}},
    ladder:{...demo.tiles.stone,physics:{mode:'ladder'}},
    paint:{...demo.tiles.stone,physics:{mode:'static'}},
  },
  rooms:{yard:{cols:20,rows:12,entities:[{sprite:'hero',name:'Hero',player:0,x:104,y:112}],
    layers:[{collidable:true,cells:[[4,5,'stone',0],[5,5,'ladder',0]]},{cells:[[3,4,'paint',0],[4,5,'paint',0]]}]}},
};
const game=parseScript(`on game startup
  set_display_resolution(128, 96)
end
`);
const room=parseScript(`on init
  camera(168, 120)
end

on b
  camera_zoom(2)
end
`);
const actor=parseScript(`on tick
  global.left = camera.left()
  global.top = camera.top()
  global.right = camera.right()
  global.bottom = camera.bottom()
  global.width = camera.width()
  global.height = camera.height()
  flag.at_edge = camera.touching_edge(entity.id, "left")
  flag.visible = camera.on_screen(entity.id)
  flag.room_edge = camera.touching_room_edge(entity.id, "left")
  flag.stone = tile.touching(entity.id, "stone", "top")
  flag.wrong_side = tile.touching(entity.id, "stone", "bottom")
  flag.decor = tile.touching_kind(entity.id, "decorative", "any")
  flag.paint = tile.touching(entity.id, "paint", "left")
  flag.any_left = tile.touching_kind(entity.id, "any", "left")
  flag.ladder = tile.touching_kind(entity.id, "ladder", "any")
  global.modulus = math.mod(-5, 3)
  global.remainder = -5 % 3
  global.clamped = math.clamp(9, 0, 4)
  global.real_floor = math.floor(2.5)
  global.whole_division = 5 / 2
  global.zero_division = 5 / global.zero_divisor + 1
  global.big_zero_division = (10000000000 * 10000000000) / global.zero_divisor + 1
  global.exact = (9007199254740991 + 100) - 9007199254740991
  global_real.sum = 1 + 0.25
  change global_real.sum by 2
  global_real.difference = 1.25 - 1
  global_real.product = 2 * 2.5
  global_real.quotient = 5 / 2.0
  global_real.zero_quotient = 5 / global_real.zero_divisor + 0.5
  global_real.signed_zero_quotient = 5.0 / (0.0 * -1.0) + 0.5
  global_real.remainder = -5.5 % 3
  global_real.modulus = math.mod(-5, 3.5)
  global_real.clamped = math.clamp(9, 0, 4.5)
  global_real.low_bound = math.clamp(1, 1.5, 2)
  global_real.minimum = math.min(2, 1.5)
  global_real.maximum = math.max(2.5, 3)
  global_real.converted = math.to_real(1.5)
  flag.mixed_equal = 2 == 2.0
  flag.mixed_order = 2 < 2.5 and 3.25 >= 3
  global_real.mixed = math.lerp(10, 50, 0.25)
  global_real.hypotenuse = math.hypot(3, 4)
  global_real.root = math.sqrt(9)
  global.integer_part = math.to_integer(7.8)
  if pressed.up then
    global.equal_bounds = math.random_integer(-5, -5)
    global_real.equal_bounds = math.random_real(2.5, 2.5)
    global.random = math.random_integer(5, -5)
    global_real.fraction = math.random_real(3, 2)
  else
    global.random = math.random_integer(-5, 5)
    global_real.fraction = math.random_real(2, 3)
  end
  global_string.text = string.join("A", "🪿é")
  global.length = string.length(global_string.text)
  global_string.letter = string.letter(global_string.text, 2)
  global_string.outside = string.letter(global_string.text, 4)
  global_string.range = string.slice(global_string.text, 2, 3)
  flag.contains = string.contains(global_string.text, "🪿")
  global.found = string.index_of(global_string.text, "é")
  global.missing = string.index_of(global_string.text, "x")
  global_string.renamed = string.upper(string.replace(string.trim(" hi hi "), "hi", "go"))
  global_string.lower = string.lower("É")
  global_string.numbers = string.join(string.from_integer(4), string.from_real(0.5))
end

on a
  set_position(132, 124)
end

on x
  set_position(8, 112)
end
`);
assert.deepEqual(parseScript(formatScript(actor)),actor);

// Exercise the same Blockly encoding and decoding used by the editor for every selector.
function blockModel(state) {
  return {type:state.type,
    getFieldValue:name=>state.fields?.[name],
    getInputTargetBlock:name=>{
      const child=state.inputs?.[name]?.block??state.inputs?.[name]?.shadow;
      return child?blockModel(child):null;
    }};
}
for (const [name,[,,,parameters]] of Object.entries(reporters)) {
  const args=parameters.map(([type,value])=>type==='tile'?'stone':value);
  const expression={call:name,args};
  assert.deepEqual(readValue(blockModel(reporterBlock(name,args))),expression,name);
  assert.deepEqual(readValue(blockModel(writeValue(expression))),expression,name);
}
const inlineNumber=numericSlot(2).shadow;
inlineNumber.fields.value=2.75;
assert.deepEqual(readValue(blockModel(inlineNumber)),{real:2.75});
for(const source of ['-(5)','-(2.75)','-global.speed','-(-global.speed)']){
  const expression=parseScriptValue(source);
  const block=writeValue(expression);
  assert.equal(block.type,'waffle_negate');
  assert.deepEqual(readValue(blockModel(block)),expression);
  assert.deepEqual(parseScriptValue(formatScriptValue(expression)),expression);
}
const importedClamp={call:'math.clamp',args:[1,2,3]};
const importedBlock=writeValue({call:'string.from_integer',args:[importedClamp]},new Set(['math']));
assert.equal(importedBlock.inputs.arg0.block.type,'waffle_function_call');
assert.equal(importedBlock.inputs.arg0.block.fields.name,'math.clamp');

const cartridge=await compileProject('demo',{project,scripts:new Map([['game',game],['room:yard',room],['hero',actor]])});
assert.equal(cartridge.runtimeAbi,15);
initSync({module:await readFile('web-built/runtime/runtime_bg.wasm')});
const runtime=Runtime.from_cartridge(pack(cartridge));
const step=(mask=0)=>{
  const frame=decodeFrame(runtime.step_buttons(mask));
  assert.equal(frame.events.find(event=>event.kind==='script_error')?.message,undefined);
  return {frame,...decodeSave(runtime.save_game())};
};
const {frame,globals,flags}=step();
assert.deepEqual(frame.viewport,[104,72,128,96]);
assert.deepEqual(['left','top','right','bottom','width','height'].map(key=>Number(globals[key])),[104,72,232,168,128,96]);
assert.equal(flags.includes('at_edge'),true);
assert.equal(flags.includes('visible'),true);
assert.equal(flags.includes('room_edge'),false);
assert.equal(flags.includes('stone'),true);
assert.equal(flags.includes('wrong_side'),false);
assert.equal(flags.includes('decor'),true);
assert.equal(flags.includes('paint'),false);
assert.equal(flags.includes('any_left'),false);
assert.equal(flags.includes('ladder'),false);
for(const [key,value] of Object.entries({modulus:1,remainder:-2,clamped:4,'real.mixed':20,'real.hypotenuse':5,'real.root':3,integer_part:7,length:3,found:3,missing:0}))
  assert.equal(Number(globals[key]??0),value,key);
for(const [key,value] of Object.entries({real_floor:2,whole_division:2,zero_division:1,big_zero_division:1,exact:100,
  'real.sum':3.25,'real.difference':0.25,'real.product':5,'real.quotient':2.5,'real.zero_quotient':0.5,'real.signed_zero_quotient':0.5,
  'real.remainder':-2.5,'real.modulus':2,'real.clamped':4.5,'real.low_bound':1.5,'real.minimum':1.5,'real.maximum':3,'real.converted':1.5}))
  assert.equal(Number(globals[key]),value,key);
assert.ok(flags.includes('mixed_equal')&&flags.includes('mixed_order'));
for(const [key,value] of Object.entries({text:'A🪿é',letter:'🪿',outside:'',range:'🪿é',renamed:'GO GO',lower:'é',numbers:'40.5'}))
  assert.equal(globals['text.'+key]??'',value,key);
assert.equal(flags.includes('contains'),true);
assert.ok(Number(globals.random)>=-5&&Number(globals.random)<=5);
assert.ok(Number(globals['real.fraction'])>=2&&Number(globals['real.fraction'])<3);
const checkpoint=runtime.save_game(),next=step();
runtime.load_game(checkpoint);
const repeated=step();
assert.equal(repeated.globals.random,next.globals.random);
assert.equal(repeated.globals['real.fraction'],next.globals['real.fraction']);
runtime.load_game(checkpoint);
const reversed=step(1);
assert.equal(reversed.globals.equal_bounds,'-5');
assert.equal(reversed.globals['real.equal_bounds'],'2.5');
assert.equal(reversed.globals.random,next.globals.random);
assert.equal(reversed.globals['real.fraction'],next.globals['real.fraction']);
assert.deepEqual(step(32).frame.viewport,[136,88,64,64]);
assert.equal(step().flags.includes('visible'),false);
step(16);
assert.equal(step().flags.includes('ladder'),true);
step(64);
assert.equal(step().flags.includes('room_edge'),true);
runtime.free();
const startupCamera=parseScript(`on game startup
  set_adaptive_display(128, 128, 512, 512, 2)
  global.startup_width = camera.width()
end
`);
const adaptive=await compileProject('demo',{project,scripts:new Map([['game',startupCamera]])});
const adaptiveRuntime=Runtime.from_cartridge_with_view(pack(adaptive),undefined,1,undefined,400,300,false);
assert.equal(decodeSave(adaptiveRuntime.save_game()).globals.startup_width,'320');
const cameraBeforeFullscreen=decodeFrame(adaptiveRuntime.snapshot()).viewport;
assert.deepEqual(cameraBeforeFullscreen.slice(2),[320,224]);
adaptiveRuntime.set_camera_window(1920,1080,false);
assert.deepEqual(decodeFrame(adaptiveRuntime.snapshot()).viewport,cameraBeforeFullscreen);
adaptiveRuntime.free();
console.log('Passed viewport geometry, tile contact, Unicode text, numeric reporters, saved random state, and shared Blockly reporter conversion');

const groundProject={name:'Ground contact',start:'yard',tileSize:24,
  sprites:{walker:{...demo.sprites.maker,width:20,height:20,collider:'box',script:undefined,projectile:undefined,physics:{mode:'dynamic',density:1}}},
  tiles:{stone:{...demo.tiles.stone,physics:{mode:'static'}}},
  rooms:{yard:{cols:8,rows:8,entities:[{sprite:'walker',name:'Walker',x:84,y:100}],
    layers:[{collidable:true,cells:Array.from({length:8},(_,x)=>[x,5,'stone',0])}]}}};
const groundScript=parseScript(`on tick
  flag.left = tile.touching_kind(entity.id, "solid", "left")
  flag.right = tile.touching_kind(entity.id, "solid", "right")
  flag.standing = tile.touching_kind(entity.id, "solid", "top")
end`);
const groundCart=await compileProject('demo',{project:groundProject,scripts:new Map([['walker',groundScript]])});
const groundRuntime=Runtime.from_cartridge(pack(groundCart));
for(let i=0;i<120;i++)groundRuntime.step_buttons(0);
const groundFlags=decodeSave(groundRuntime.save_game()).flags;
assert.deepEqual(groundFlags,['standing']);
groundRuntime.free();
console.log('Passed resting body is not side-touching the floor');

const fallProject={name:'Fall event',start:'yard',tileSize:24,
  sprites:{faller:{...demo.sprites.maker,width:12,height:12,collider:'box',script:undefined,projectile:undefined,physics:{mode:'none'}}},
  rooms:{yard:{cols:8,rows:8,entities:[{sprite:'faller',name:'Faller',x:96,y:24}]}}};
const fallScript=parseScript(`on tick
  velocity(0, 16)
end
on fall
  flag.fell = true
end
on destroy
  flag.destroyed = true
end`);
const exitProject={name:'Fall exit',start:'top',tileSize:24,
  sprites:{faller:fallProject.sprites.faller},
  rooms:{top:{cols:8,rows:8,entities:[{sprite:'faller',name:'Faller',player:0,x:96,y:24}],
    exits:{down:{mode:'fixed',targets:['bottom']}}},bottom:{cols:8,rows:40,entities:[]}}};
assert.deepEqual(parseScript(formatScript(fallScript)),fallScript);
assert.throws(()=>compileScript(parseScript('on fall\n  wait(1)\nend'),{},undefined,{roomScript:true}),/entity script/);
const fallCart=await compileProject('demo',{project:fallProject,scripts:new Map([['faller',fallScript]])});
assert.equal(fallCart.runtimeAbi,36);
const fallRuntime=Runtime.from_cartridge(pack(fallCart));
for(let i=0;i<200;i++)fallRuntime.step_buttons(0);
assert.deepEqual(decodeSave(fallRuntime.save_game()).flags,['destroyed','fell']);
fallRuntime.free();
const exitCart=await compileProject('demo',{project:exitProject,scripts:new Map([['faller',fallScript]])});
const exitRuntime=Runtime.from_cartridge(pack(exitCart));
let exited=false;
for(let i=0;i<200&&!exited;i++){
  exitRuntime.step_buttons(0);
  const state=decodeSave(exitRuntime.save_game());
  exited=state.room==='bottom';
  if(exited)assert.equal(state.flags.includes('fell'),false,'A downward room exit suppresses the fall event');
}
assert.equal(exited,true);
exitRuntime.free();
console.log('Passed fall-off-map event runs before default removal and yields to room exits');

const normalScript=parseScript(`on tick
  global_real.sample = math.random_normal(7, 2)
  global.rounded = math.random_normal_integer(40, 4)
  global_real.fixed = math.random_normal(-1.25, 0)
  global.fixed_integer = math.random_normal_integer(2.5, 0)
end
`);
const normalCart=await compileProject('demo',{project,scripts:new Map([['hero',normalScript]])});
assert.equal(normalCart.runtimeAbi,34);
const normal=Runtime.from_cartridge(pack(normalCart));
try{
  const stepNormal=()=>{
    normal.advance_buttons(0,1);
    return decodeSave(normal.save_game()).globals;
  };
  const checkpoint=normal.save_game();
  const first=stepNormal();
  assert.equal(first['real.fixed'],'-1.25');
  assert.equal(first.fixed_integer,'3');
  assert.ok(Number.isInteger(Number(first.rounded)));
  normal.load_game(checkpoint);
  assert.deepEqual(stepNormal(),first,'Normal draws replay from the saved seed');
  const samples=Array.from({length:1024},()=>Number(stepNormal()['real.sample']));
  const mean=samples.reduce((sum,value)=>sum+value,0)/samples.length;
  const deviation=Math.sqrt(samples.reduce((sum,value)=>sum+(value-mean)**2,0)/samples.length);
  assert.ok(Math.abs(mean-7)<.25);
  assert.ok(Math.abs(deviation-2)<.25);
}finally{normal.free();}
console.log('Passed seeded normal distributions for real and integer reporters');

const signSource=`on tick
  global.negative = math.sign(-7)
  global.zero_offset = math.sign(0) + 10
  global.positive = math.sign(7)
  global.negative_real = math.sign(-0.125)
  global.zero_real_offset = math.sign(0.0) + 10
  global.negative_zero_offset = math.sign(0.0 * -1.0) + 10
  global.positive_real = math.sign(0.125)
  global.large = math.sign(-10000000000 * 10000000000)
end
`;
const signScript=parseScript(signSource);
assert.deepEqual(parseScript(formatScript(signScript)),signScript);
const signCart=await compileProject('demo',{project,scripts:new Map([['hero',signScript]])});
assert.equal(signCart.runtimeAbi,42);
const signRuntime=Runtime.from_cartridge(pack(signCart));
try{
  signRuntime.advance_buttons(0,1);
  assert.deepEqual(decodeSave(signRuntime.save_game()).globals,{
    negative:'-1',zero_offset:'10',positive:'1',negative_real:'-1',zero_real_offset:'10',
    negative_zero_offset:'10',positive_real:'1',large:'-1',
  });
}finally{signRuntime.free();}
assert.throws(()=>compileScript(parseScript('on tick\n  global.x = math.sign(true)\nend')),/requires numeric values/);
console.log('Passed sign of integers, arbitrary-precision integers, and reals');

const negateScript=parseScript(`on tick
  global.input = 7
  global.output = -global.input * 2 + 1
  global.big = -(10000000000 * 10000000000)
  global_real.output = -(-0.25)
end
`);
const negateCart=await compileProject('demo',{project,scripts:new Map([['hero',negateScript]])});
assert.ok(negateCart.runtimeAbi<42,'Negation uses existing player bytecode');
const negateRuntime=Runtime.from_cartridge(pack(negateCart));
try{
  negateRuntime.advance_buttons(0,1);
  assert.deepEqual(decodeSave(negateRuntime.save_game()).globals,{
    input:'7',output:'-13',big:'-100000000000000000000','real.output':'0.25',
  });
}finally{negateRuntime.free();}
assert.throws(()=>compileScript(parseScript('on tick\n  global.x = -(true)\nend')),/requires numeric operands/);
console.log('Passed unary minus for integers, arbitrary-precision integers, and reals');

const pixelProject={name:'Pixel physics',start:'room',tileSize:24,physicsUnits:'pixels',
  sprites:{body:{source:'assets/sprites/key.png',width:8,height:8,physics:{mode:'dynamic',mass:64}}},
  rooms:{room:{cols:16,rows:12,gravity:384,entities:[{sprite:'body',name:'Mover',player:0,x:108,y:108}]}}};
const pixelScript=parseScript(`def half(speed: real)
  return speed / 2
end
on tick
  global.vx = entity.vx
  global_real.vx = entity.vx(entity.id)
  global_real.vy = entity.vy_real
  global_real.mass = entity.mass
  global_real.target_mass = entity.mass(entity.id)
  global_real.gravity = physics.gravity()
end
on a
  local_real.limit = 48
  velocity(math.clamp(50.25, -48, local_real.limit), -3.5)
  entity_velocity(entity.id, entity.vx_real + half(1), entity.vy_real)
  impulse(640, 0)
  push_entity(entity.id, 640, 0)
  force(3840, 0)
  force_entity(entity.id, 3840, 0)
end`);
const pixelRoom=parseScript('on init\n  set_room_gravity(120)\nend');
const pixelCart=await compileProject('demo',{project:pixelProject,scripts:new Map([['body',pixelScript],['room:room',pixelRoom]])});
assert.equal(pixelCart.runtimeAbi,19);
const pixelRuntime=Runtime.from_cartridge(pack(pixelCart));
pixelRuntime.advance_buttons(16,1);
pixelRuntime.advance_buttons(0,1);
const pixelGlobals=decodeSave(pixelRuntime.save_game()).globals;
assert.equal(pixelGlobals.vx,'70');
for(const [key,value] of Object.entries({'real.vx':70.5,'real.vy':-1.5,'real.mass':64,'real.target_mass':64,'real.gravity':120}))
  assert.ok(Math.abs(Number(pixelGlobals[key])-value)<.001,`${key}: expected ${value}, got ${pixelGlobals[key]}`);
pixelRuntime.free();
console.log('Passed pixel gravity, velocity, mass, force, and impulse checks');

const contactProject={...project,audio:demo.audio,
  sprites:{hero:project.sprites.hero,partner:{...project.sprites.hero,physics:{mode:'dynamic',gravity:0}}},
  rooms:{yard:{cols:20,rows:12,entities:[{sprite:'hero',name:'Hero',player:0,x:100,y:100},
    {sprite:'partner',name:'Partner',x:100,y:100}]}}};
const contactHero=parseScript(`on start
  sound("hit")
end
on tick
  flag.touch = entity.touching(entity.find("Partner"))
  flag.self = entity.touching(entity.id)
  flag.missing = entity.touching(entity.find("Missing"))
end
on a
  stop_sound(entity.find("Partner"))
  sound("hit")
  stop_sound(entity.id)
  sound("hit")
end
on b
  set_position(200, 100)
end`);
const touching=contactHero.events.tick[0].value;
assert.deepEqual(readValue(blockModel(writeValue(touching))),touching);
assert.deepEqual(parseScript(formatScript(contactHero)),contactHero);
const partnerSound=parseScript('on start\n sound("hit")\nend');
const contactCart=await compileProject('demo',{project:contactProject,scripts:new Map([['hero',contactHero],['partner',partnerSound]])});
assert.equal(contactCart.runtimeAbi,20);
const contactRuntime=Runtime.from_cartridge(pack(contactCart));
const start=decodeFrame(contactRuntime.step_buttons(0));
const heroId=start.actors.find(({name})=>name==='Hero').id, partnerId=start.actors.find(({name})=>name==='Partner').id;
assert.deepEqual(start.sounds,[heroId,partnerId].map(entity=>({kind:'play',entity,sound:'hit'})));
contactRuntime.step_buttons(0);
assert.deepEqual(decodeSave(contactRuntime.save_game()).flags,['touch']);
assert.deepEqual(decodeFrame(contactRuntime.step_buttons(16)).sounds,[
  {kind:'stop',entity:partnerId},{kind:'play',entity:heroId,sound:'hit'},
  {kind:'stop',entity:heroId},{kind:'play',entity:heroId,sound:'hit'},
]);
contactRuntime.step_buttons(32);
contactRuntime.step_buttons(0);
assert.deepEqual(decodeSave(contactRuntime.save_game()).flags,[]);
contactRuntime.free();

const sideProject={...contactProject,sprites:{...contactProject.sprites,
  partner:{...contactProject.sprites.partner,width:8,height:8}},
  rooms:{yard:{...contactProject.rooms.yard,entities:[
    contactProject.rooms.yard.entities[0],
    ...[['Left',90,100],['Right',110,100],['Above',100,90],['Below',100,110]]
      .map(([name,x,y])=>({sprite:'partner',name,x,y})),
  ]}}};
const sideUnit=parseScript(`
proc remember(target)
  if entity.is_type(target, "partner") then
    global.\`left partner\` = target
  end
end
on tick
  global.\`contact count\` = 0
  for each contact
    change global.\`contact count\` by 1
    if entity.touching_my_side(contact.entity, "left") then
      remember(contact.entity)
    end
  end
  flag.left = entity.touching_my_side(entity.named("Left"), "left")
  flag.right = entity.touching_my_side(entity.named("Right"), "right")
  flag.top = entity.touching_my_side(entity.named("Above"), "top")
  flag.bottom = entity.touching_my_side(entity.named("Below"), "bottom")
  flag.wrong = entity.touching_my_side(entity.named("Left"), "right")
  for each contact
    if not entity.touching_my_side(contact.entity, "bottom") then
      continue
    end
    global.bottom_entity = contact.entity
    break
  end
end`);
assert.deepEqual(parseScript(formatScript(sideUnit)),sideUnit);
const sideCheck=sideUnit.events.tick.find(row=>row.name==='left').value;
assert.deepEqual(readValue(blockModel(writeValue(sideCheck))),sideCheck);
const sideCart=await compileProject('demo',{project:sideProject,scripts:new Map([['hero',sideUnit]])});
assert.equal(sideCart.runtimeAbi,24);
const sideRuntime=Runtime.from_cartridge(pack(sideCart));
const sideFrame=decodeFrame(sideRuntime.step_buttons(0));
sideRuntime.step_buttons(0);
const sideSave=decodeSave(sideRuntime.save_game());
const idOf=name=>String(sideFrame.actors.find(actor=>actor.name===name).id);
assert.deepEqual(sideSave.flags,['bottom','left','right','top']);
assert.equal(sideSave.globals['contact count'],'4');
assert.equal(sideSave.globals['left partner'],idOf('Left'));
assert.equal(sideSave.globals.bottom_entity,idOf('Below'));
sideRuntime.free();

const trackProject={...contactProject,rooms:{yard:contactProject.rooms.yard,other:contactProject.rooms.yard}};
const tracks=parseScript(`
on start
  set_room_music("music")
  set_room_ambience("hit")
  draw_hud_sprite("portrait", "partner", "top_right", 8, 8, 2)
  draw_background_sprite("cloud", "partner", 8, 8, 0.5, 1)
  counter("berries", 4)
  bar("stamina", 3, 10)
  set_text_color("#123456")
  draw_text("first", "First", "", "top_left", 4, 4)
  set_text_color("#f9e2af")
  draw_text("second", "Second", "", "top_left", 4, 14)
end
on a
  set_room_music("music", "restart")
end
on b
  draw_space("hud")
  rect(12, 10, 8, 9)
  draw_space("world")
  rect(12, 10, 8, 9)
  room("other")
end`);
assert.deepEqual(parseScript(formatScript(tracks)),tracks);
const otherTracks=parseScript('on start\n  set_room_music("music")\nend\non a\n  set_room_ambience("hit", "restart")\n  hide("first")\nend');
const trackCart=await compileProject('demo',{project:trackProject,scripts:new Map([['room:yard',tracks],['room:other',otherTracks]])});
assert.equal(trackCart.runtimeAbi,25);
const trackRuntime=Runtime.from_cartridge(pack(trackCart));
const trackFrame=buttons=>decodeFrame(trackRuntime.step_buttons(buttons));
const entered=trackFrame(0);
assert.equal(entered.roomSettings.audioRestarts,undefined);
assert.deepEqual(entered.roomSettings.textColor,[249,226,175]);
assert.deepEqual(entered.hudText.first.color,[18,52,86]);
assert.deepEqual(entered.hudText.second.color,[249,226,175]);
assert.deepEqual(trackFrame(16).roomSettings.audioRestarts,[1,0]);
const across=trackFrame(32);
assert.equal(across.room,'other');
assert.equal(across.roomSettings.music,'music');
assert.deepEqual(across.roomSettings.textColor,entered.roomSettings.textColor);
assert.equal(across.hudText,undefined,'Room-local labels are cleared when the room changes');
assert.deepEqual(across.hudSprites.portrait.offset,entered.hudSprites.portrait.offset);
assert.deepEqual(across.counters,{berries:4});
assert.deepEqual(across.bars,{stamina:[3,10]});
assert.equal(across.backgroundSprites,undefined);
assert.deepEqual(across.shapes.map(shape=>shape.hud),[true]);
assert.deepEqual(across.roomSettings.audioRestarts,[1,0]);
const changed=trackFrame(16);
assert.deepEqual(changed.roomSettings.audioRestarts,[1,1]);
assert.equal(changed.hudText,undefined);
trackRuntime.load_game(trackRuntime.save_game());
assert.deepEqual(decodeFrame(trackRuntime.snapshot()).hudText,changed.hudText);
trackRuntime.reset();
assert.equal(decodeFrame(trackRuntime.snapshot()).hudSprites,undefined);
trackRuntime.free();

const voices=[];
let finishDecode;
globalThis.AudioContext=class {
  resume() { return Promise.resolve(); }
  close() { return Promise.resolve(); }
  decodeAudioData() { return new Promise(resolve=>finishDecode=resolve); }
  createGain() { return {gain:{},connect(){}}; }
  createBufferSource() {
    return {connect(){},start(){voices.push(this);},stop(){this.stopped=true;this.onended?.();}};
  }
};
const audio=createAudio();
audio.setCart({audio:{hit:{format:'wav',data:[]}},rooms:{yard:{music:'hit'}}});
await audio.toggle();
audio.setRoom('yard');
audio.apply(start.sounds);
audio.apply([{kind:'stop',entity:heroId}]);
finishDecode({});
await new Promise(setImmediate);
assert.deepEqual(voices.map(({loop})=>loop),[true,false]);
audio.apply([{kind:'play',entity:heroId,sound:'hit'}]);
await new Promise(setImmediate);
audio.apply([{kind:'stop',entity:partnerId}]);
assert.deepEqual(voices.map(voice=>Boolean(voice.stopped)),[false,true,false]);
audio.apply([{kind:'room_changed'},{kind:'stop',entity:heroId}]);
assert.equal(voices[2].stopped,undefined);
audio.setRoom('other',{music:'hit',ambience:'hit'});
await new Promise(setImmediate);
assert.equal(voices.length,4);
assert.equal(voices[0].stopped,undefined);
audio.setRoom('yard',{music:'hit',ambience:'',audioRestarts:[0,0]});
assert.equal(voices[3].stopped,true);
assert.equal(voices[0].stopped,undefined);
audio.setRoom('yard',{music:'hit',audioRestarts:[1,0]});
await new Promise(setImmediate);
assert.equal(voices[0].stopped,true);
assert.equal(voices.length,5);
audio.setRoom('other',{music:'hit',audioRestarts:[1,0]});
await new Promise(setImmediate);
assert.equal(voices.length,5);
assert.equal(voices[4].stopped,undefined);
audio.dispose();
delete globalThis.AudioContext;
console.log('Passed entity contact, ordered sound commands, and scoped browser audio cancellation');

const typewriter=parseScript(`
on tick
  type_text("note", "Aé🪿Z", "", "top_left", 4, 4, 30, true)
end
on a
  hide("note")
end
on b
  draw_text("note", "instant", "", "top_left", 4, 4)
end`);
assert.deepEqual(parseScript(formatScript(typewriter)),typewriter);
const typedCart=await compileProject('demo',{project:trackProject,scripts:new Map([['room:yard',typewriter]])});
assert.equal(typedCart.runtimeAbi,41);
const typer=Runtime.from_cartridge(pack(typedCart));
const reveal=(buttons=0)=>decodeFrame(typer.step_buttons(buttons)).hudText?.note?.value;
assert.equal(reveal(),'|');
assert.equal(reveal(),'|');
assert.equal(reveal(),'A|');
const halfway=typer.save_game();
assert.equal(reveal(),'A|');
assert.equal(reveal(),'Aé|');
typer.load_game(halfway);
assert.equal(reveal(),'A|');
assert.equal(reveal(),'Aé|');
assert.equal(reveal(),'Aé|');
assert.equal(reveal(),'Aé🪿|');
assert.equal(reveal(),'Aé🪿|');
assert.equal(reveal(),'Aé🪿Z');
assert.equal(reveal(),'Aé🪿Z');
assert.equal(reveal(16),undefined);
assert.equal(reveal(),'|');
assert.equal(reveal(32),'instant');
typer.free();
console.log('Passed typewriter rate, Unicode, repeated updates, save restoration, and clearing persistent HUD labels');
