import {decodeFrame,decodeWireFrame} from '../src/frame.mjs';
import {decodeSave} from '../src/save.mjs';
import assert from 'node:assert/strict';
import {readFile} from 'node:fs/promises';
import {compileProject} from '../src/compiler.mjs';
import {compileScript} from '../src/script.mjs';
import {initialRoomScript} from '../src/room-script.mjs';
import {updateRoomExit,updateRoomInit} from '../src/room-exits.mjs';
import {resizeRoom} from '../src/room-geometry.mjs';
import {pack} from '../src/pack.mjs';
import {parseScript,formatScript} from '../src/wafflescript.mjs';
import {Runtime,initSync} from '../web-built/runtime/runtime.js';

const sample=JSON.parse(await readFile('demo/project.json','utf8'));
const project={name:'Script surfaces',tileSize:24,start:'yard',
  sprites:{hero:{...sample.sprites.maker,script:undefined,projectile:undefined,physics:{mode:'dynamic',health:20,fixed:true}}},
  tiles:{stone:sample.tiles.stone},
  items:{token:{}},
  rooms:{yard:{title:'Script surfaces',cols:12,rows:8,view:'platformer',
    entities:[{sprite:'hero',x:60,y:76,player:0,name:'Hero'},{sprite:'hero',x:147,y:76,player:1,name:'Spare'}],
    layers:[{collidable:true,cells:[[2,5,'stone',0],...Array.from({length:8},(_,i)=>[i+3,5,'stone',1])]}]}},
};
const kernel=Array.from({length:9},()=> ' * 1.02 - 0.01').reduce((body,op)=>'('+body+op+')','global_real.energy');
const game=parseScript(`object effect
  strength: real = 1
end
object item
  amount: integer = 1
  enchantment: effect
end
object player
  ready: boolean = false
end
inventory backpack: item
array ranks: integer
game_properties: item
player_properties: player
global energy = 1.0
global score = 0
global last_x = 0.0
global spike_hits = 0
global timers = 0
global connected_at_start = false
global connections = 0
global disconnections = 0
flag touched_top = false
const damage = 3
event spike = "Spike"
input pause_game = menu
menu pause = "Pause", "Resume"

on init
  inventory_append("backpack", "item")
  inventory_create_child("backpack", 1, "enchantment")
  global_real.initial_strength = inventory.get("backpack", 1, "enchantment.strength")
  inventory_set("backpack", 1, "enchantment.strength", 2)
  global_real.updated_strength = inventory.get("backpack", 1, "enchantment.strength")
  inventory_set("game", 1, "amount", 8)
  inventory_set("players", 2, "ready", true)
  inventory_set("game", 1, "globals.score", 2)
  inventory_set("players", 2, "items.token", 3)
  give_player("token", 2, 1)
  set_entity_persistence(entity.find("Spare"), true)
  set_entity_always_active(entity.find("Spare"), true)
  array_append("ranks", inventory.get("backpack", 1, "amount"))
  array_append("ranks", inventory.get("game", 1, "amount"))
  array_append("ranks", inventory.get("players", 2, "items.token"))
end

on game startup
  set_display_resolution(320, 180)
  set_minimap("explored")
  set_first_controller(2)
  inventory_set("game", 1, "globals.connected_at_start", controller_connected(2))
end

on controller connected 2
  change global.connections by 1
end

on controller disconnected 2
  change global.disconnections by 1
end

on after 1 seconds
  change global.score by 1
end

on tick
  global_real.energy = ${kernel}
  set_entity_visible(entity.find("Spare"), controller_connected(2))
  if pressed.a
    assign_entity_player(entity.find("Hero"), 2)
    assign_entity_player(entity.find("Spare"), 1)
  end
  draw_space("hud")
  fill("#ff0000")
  no_stroke()
  rect(12, 10, 8, 9)
end
`);
assert.equal(formatScript(parseScript(formatScript(game))),formatScript(game));
const tile=parseScript(`on start
  set_tile_playback("still")
  set_tile_friction(0.02)
end
on every 0.25 seconds
  advance_tile_frame(1)
  change global.timers by 1
end
on collide
  if entity.is_player(entity.other) and entity.on_tile_top(entity.other)
    flag.touched_top = true
    global_real.last_x = entity.x(entity.other)
    set_entity_boolean(entity.other, "stable", true)
    damage_entity(entity.other, const.damage)
    emit_event_with_entity("spike", entity.other)
    set_tile_playback("once")
    force_entity(entity.other, 0, -40)
  end
end
`);
const hero=parseScript(`on received.spike
  if entity.event_entity == entity.id
    change global.spike_hits by 1
  end
end
`);
assert.equal(formatScript(parseScript(formatScript(tile))),formatScript(tile));
const room=initialRoomScript(project.rooms.yard,{cameraZoom:1.5, cameraBottomInset:2, background:'#223344', backgroundImage:'assets/sprites/key.png',border:'open'});
const scripts=new Map([['game',game],['tile:stone',tile],['hero',hero],['room:yard',room]]);
const typeInit=(body,event='init')=>parseScript('on '+event+'\n  init_properties\n'+body+'\n  end\nend\n');
const wall=typeInit('    property mode = "static"\n    property friction = 0.8');
const water=typeInit('    property mode = "fluid"\n    property density = 2.5\n    property drag = 3');
const entity=typeInit('    property mode = "static"\n    property density = 4\n    set_entity_team(entity.id, 2)\n    set_entity_boolean(entity.id, "ready", true)');
assert.equal(formatScript(parseScript(formatScript(water))),formatScript(water));
assert.deepEqual(compileScript(wall,{},undefined,{tileScript:true}).events,{});
assert.throws(()=>compileScript(typeInit('    property density = global_real.water'),{},undefined,{tileScript:true}),/literal number/);
assert.throws(()=>compileScript(typeInit('    property density = 1','tick'),{},undefined,{tileScript:true}),/directly below On init/);
assert.throws(()=>compileScript(water,{},undefined,{roomScript:true}),/entity type or tile variant/);
assert.throws(()=>compileScript(typeInit('    property scale = 0')),/Sprite scale must be greater than 0/);
assert.throws(()=>compileScript(typeInit('    property scale = 2'),{},undefined,{tileScript:true}),/Unknown initial property scale/);
assert.throws(()=>compileScript(typeInit('    set_entity_team(3, 2)')),/Use This entity/);
const definitions=structuredClone(project);
definitions.tiles.water=sample.tiles.stone;
definitions.rooms.yard.layers[0].cells.push([1,3,'water',0],[2,3,'water',1]);
const initial=await compileProject('demo',{project:definitions,scripts:new Map([
  ['hero',entity],['tile:stone',wall],['tile:water',water],['room:yard',room],
])});
assert.equal(initial.sprites.hero.physics.mode,'static');
assert.equal(initial.sprites.hero.physics.density,4);
assert.ok(initial.sprites.hero.program.init?.b.length);
assert.ok(!Object.hasOwn(initial.sprites,'@tile/stone/0'));
assert.ok(!Object.hasOwn(initial.sprites,'@tile/water/0'));
assert.ok(initial.rooms.yard.solids.some(solid=>solid.physics.mode==='static'&&solid.physics.friction===0.8));
assert.equal(initial.rooms.yard.entities.find(entry=>entry.tile==='water').physics.density,2.5);
assert.deepEqual(initial.tilePreviews.water.variantModes.slice(0,2),['fluid','fluid']);
assert.equal(initial.roomPreviewBackgrounds.yard,'assets/sprites/key.png');
const scriptFirst=structuredClone(project);
scriptFirst.flags={gate:false};
scriptFirst.rooms.yard.layers[0].name='Ground';
scriptFirst.sprites.hero.frameColliders={0:[{kind:'rectangle',x:2,y:2,w:8,h:8}]};
const authoredEntity=typeInit('    property width = 18\n    property gravity_mode = "script"\n    property collider = "silhouette"\n    property always_active = true');
const authoredRoom=typeInit('    property room_view = "top_down"\n    instance_property("Hero", "health", 15)\n    instance_property("Hero", "remember_state", true)\n    instance_property("Hero", "respawn_mode", "never")\n    instance_property("Spare", "player", 3)\n    layer_property("Ground", "spawn_flag", "gate")');
const authored=await compileProject('demo',{project:scriptFirst,scripts:new Map([['hero',authoredEntity],['room:yard',authoredRoom]])});
const authoredHero=authored.rooms.yard.entities.find(entity=>entity.name==='Hero');
assert.equal(authored.sprites.hero.width,18);
assert.equal(authored.sprites.hero.collider[0].kind,'polygon');
assert.equal(authored.sprites.hero.scriptGravity,true);
assert.equal(authored.sprites.hero.alwaysActive,true);
assert.equal(authoredHero.physics.health,15);
assert.equal(authoredHero.persistence,'sprite/Hero');
assert.equal(authoredHero.respawn.mode,'never');
assert.ok(authored.rooms.yard.entities.some(entity=>entity.conditions?.some(([flag])=>flag==='gate')));
assert.equal(authored.rooms.yard.gravity,0);
assert.equal(authored.roomAuthoring.yard.view,'top_down');
assert.equal(authored.rooms.yard.entities.find(entity=>entity.name==='Spare').player,2);
assert.equal(authored.roomAuthoring.yard.players.Spare,2);
const scaledEntity=typeInit('    property width = 18\n    property scale = 0.5');
const scaled=await compileProject('demo',{project:scriptFirst,scripts:new Map([['hero',scaledEntity],['room:yard',authoredRoom]])});
const baseSprite=authored.sprites.hero, scaledSprite=scaled.sprites.hero;
assert.deepEqual([scaledSprite.width,scaledSprite.height],[baseSprite.width/2,baseSprite.height/2]);
const half=points=>points.map(point=>point.map(coordinate=>coordinate/2));
assert.deepEqual(scaledSprite.collider[0].points,half(baseSprite.collider[0].points));
assert.deepEqual(scaledSprite.frameColliders['sprite/hero/0'][0].points,half(baseSprite.frameColliders['sprite/hero/0'][0].points));
await assert.rejects(compileProject('demo',{project:scriptFirst,scripts:new Map([['hero',typeInit('    property scale = 0.001')]])}),/Invalid scaled sprite width/);
const visualLayer=typeInit('    layer_property("Ground", "collidable", false)');
const visual=await compileProject('demo',{project:scriptFirst,scripts:new Map([['room:yard',visualLayer]])});
assert.deepEqual(visual.roomAuthoring.yard.collision,[false]);
assert.ok(!visual.rooms.yard.solids.some(solid=>solid.y===(5.5*scriptFirst.tileSize)));
const mismatch=parseScript('array ranks: boolean');
await assert.rejects(compileProject('demo',{project,scripts:new Map([['game',mismatch]])}),/must contain integers or reals/);
const cyclic=parseScript('object box\n  inside: box\nend\ninventory backpack: box');
await assert.rejects(compileProject('demo',{project,scripts:new Map([['game',cyclic]])}),/Circular object types/);
const nested=Array.from({length:17},(_,i)=>{
  const name=index=>'box_'+String(index).padStart(2,'0');
  return 'object '+name(i)+'\n  child: '+(i?name(i-1):'integer')+'\nend';
}).join('\n');
await assert.rejects(compileProject('demo',{project,scripts:new Map([['game',parseScript(nested)]])}),/16 levels/);
const cartridge=await compileProject('demo',{project,scripts});
assert.equal(cartridge.runtimeAbi,13);
assert.equal(cartridge.controls.pause_game,cartridge.controls.menu);
assert.deepEqual(cartridge.menus.pause,{title:'Pause',options:['Resume']});
initSync({module:await readFile('web-built/runtime/runtime_bg.wasm')});
const animatedBackground=parseScript(`on init
  set_room_background_image("assets/sprites/key.png", 0.5)
  set_background_image_transform(-8, 12, 0.75)
end
on tick
  if action.right then
    set_background_image_transform(20, -6, 1.5)
  end
end`);
const backgroundCart=await compileProject('demo',{project,scripts:new Map([['room:yard',animatedBackground]])});
assert.equal(backgroundCart.runtimeAbi,37);
const backgroundRuntime=Runtime.from_cartridge(pack(backgroundCart));
try {
  const backgroundFrame=()=>decodeFrame(backgroundRuntime.snapshot()).roomSettings;
  backgroundRuntime.step_buttons(0);
  assert.deepEqual(backgroundFrame().backgroundTransform,[-8,12,0.75]);
  assert.equal(backgroundFrame().backgroundScroll,0.5);
  backgroundRuntime.step_buttons(8);
  assert.deepEqual(backgroundFrame().backgroundTransform,[20,-6,1.5]);
  const saved=backgroundRuntime.save_game();
  backgroundRuntime.reset();
  backgroundRuntime.load_game(saved);
  assert.deepEqual(backgroundFrame().backgroundTransform,[20,-6,1.5]);
}finally{backgroundRuntime.free();}
const scaledRuntime=Runtime.from_cartridge(pack(scaled));
try{
  const actor=decodeFrame(scaledRuntime.step_buttons(0)).actors.find(actor=>actor.name==='Hero');
  assert.deepEqual([actor.width,actor.height],[scaledSprite.width,scaledSprite.height]);
}finally{scaledRuntime.free();}
const loops=parseScript(`on tick
repeat 75
 repeat 2
  change global.updates by 1
 end
end
repeat (9007199254740991 * 2048)
 change global.large by 1
 wait(1)
end
end`);
const loopCartridge=pack(await compileProject('demo',{project,scripts:new Map([['game',loops]])}));
const fused=Runtime.from_cartridge(loopCartridge), singleStep=Runtime.from_cartridge(loopCartridge);
let inspected=false;
globalThis.waffleBreak=()=>!inspected;
globalThis.waffleInspect=bytes=>{
  assert.equal(decodeWireFrame(bytes).room,'yard');
  inspected=true;
};
singleStep.enable_debug();
try{
  for(let tick=0;tick<8;tick++){
    assert.deepEqual(fused.step_buttons(0),singleStep.step_buttons(0));
    assert.deepEqual(fused.save_game(),singleStep.save_game());
  }
  const saved=decodeSave(fused.save_game());
  assert.equal(saved.globals.updates,'150');
  assert.ok(Number(saved.globals.large)>0);
  assert.ok(inspected);
  assert.throws(()=>fused.load_game(new TextEncoder().encode('{}')),/Unsupported GameWaffle save version/);
}finally{
  fused.free();
  singleStep.free();
  delete globalThis.waffleBreak;
  delete globalThis.waffleInspect;
}
const oversized=parseScript('object page\n'+Array.from({length:32},(_,i)=>
  '  field_'+i+': string = "'+'a'.repeat(3072)+'"').join('\n')+'\nend\ninventory pages: page\non tick\n'+
  '  inventory_append("pages", "page")\nend');
const big=Runtime.from_cartridge(pack(await compileProject('demo',{project,scripts:new Map([['game',oversized]])})));
let budgetError=false;
for(let i=0;i<30&&!budgetError;i++)budgetError=decodeFrame(big.step_buttons(0)).events.some(event=>/collections are full/.test(event.message??''));
assert.ok(budgetError);
const boundedSave=big.save_game();
big.load_game(boundedSave);
assert.ok(decodeSave(big.save_game()).collections.inventories.pages.length<30);
big.free();
const brokenStartup=parseScript('on game startup\n set_display_resolution(1, 1)\nend');
const broken=pack(await compileProject('demo',{project,scripts:new Map([['game',brokenStartup]])}));
assert.throws(()=>Runtime.from_cartridge(broken),/Game script game_startup/);
const runtime=Runtime.from_cartridge(pack(cartridge));
const withGamepad=Runtime.from_cartridge_with_controllers(pack(cartridge),undefined,1,1);
assert.equal(decodeSave(withGamepad.save_game()).globals['bool.connected_at_start'],'1');
withGamepad.step_buttons(0);
withGamepad.set_connected_players(1);
withGamepad.step_buttons(0);
assert.equal(decodeSave(withGamepad.save_game()).globals.disconnections,'1');
withGamepad.free();
const frame=buttons=>{
  const snapshot=decodeFrame(runtime.step_buttons(buttons));
  assert.deepEqual(snapshot.events.filter(event=>event.kind==='script_error'),[]);
  return snapshot;
};
assert.deepEqual(decodeFrame(runtime.snapshot()).gameSettings.display.resolution,[320,180]);
let current=frame(0);
assert.equal(current.roomSettings.zoom,1.5);
assert.equal(current.roomSettings.cameraHeight,144);
assert.equal(current.roomSettings.border,0);
assert.equal(current.roomSettings.background,'#223344');
assert.equal(current.roomSettings.backgroundImage,'assets/sprites/key.png');
assert.ok(Object.hasOwn(cartridge.atlases.yard.entries,'room/background/assets/sprites/key.png'));
assert.equal(current.actors.some(actor=>actor.name==='Spare'),false);
assert.deepEqual(current.shapes[0].coords,[12,10,8,9,0,0]);
assert.equal(current.shapes[0].hud,true);
runtime.set_connected_players(3);
current=frame(0);
assert.equal(current.actors.find(actor=>actor.name==='Spare').player,1);
for(let i=0;i<85;i++)current=frame(0);
const saved=decodeSave(runtime.save_game());
assert.equal(saved.globals.score,'3');
assert.equal(saved.globals['real.initial_strength'],'1');
assert.equal(saved.globals['real.updated_strength'],'2');
assert.equal(saved.globals.connections,'1');
assert.ok(runtime.jit_executions()>0,'WebAssembly ran a generated numeric kernel');
const interpreted=Runtime.from_cartridge(pack(cartridge));
interpreted.set_jit_enabled(false);
interpreted.step_buttons(0);
interpreted.set_connected_players(3);
for(let i=0;i<86;i++)interpreted.step_buttons(0);
assert.equal(decodeSave(interpreted.save_game()).globals['real.energy'],saved.globals['real.energy']);
assert.equal(interpreted.jit_executions(),0);
interpreted.free();
assert.deepEqual(saved.collections.arrays.ranks,[{Integer:1},{Integer:8},{Integer:4}]);
assert.equal(saved.scene.actors.find(actor=>actor.name==='Spare').persistence,'sprite/Spare');
assert.equal(saved.scene.actors.find(actor=>actor.name==='Spare').always_active,true);
assert.ok(saved.collections.inventories.backpack[0].properties.enchantment);
assert.ok(saved.collections.inventories.players[1].properties.ready);
assert.ok(Number(saved.globals.timers)>4);
assert.ok(Number(saved.globals.spike_hits)>0);
assert.ok(Number(saved.globals['real.last_x'])>50);
assert.ok(current.actors.find(actor=>actor.name==='Hero').health<20);
current=frame(16);
assert.equal(current.actors.find(actor=>actor.name==='Hero').player,1);
assert.equal(current.actors.find(actor=>actor.name==='Spare').player,0);
const checkpoint=runtime.save_game();
runtime.reset();
assert.equal(decodeFrame(runtime.snapshot()).actors.find(actor=>actor.name==='Hero').player,0);
runtime.load_game(checkpoint);
assert.equal(decodeFrame(runtime.snapshot()).actors.find(actor=>actor.name==='Hero').player,1);
runtime.free();
console.log('Passed Game and room initialization, typed collections, tile events, controller assignment, drawing, Wasm JIT parity, and save restoration');

const placedRooms={name:'World layout',physicsUnits:'pixels',tileSize:16,start:'west',flags:{back_open:false},
  sprites:{hero:{source:sample.sprites.pilot.source,width:24,height:32,collider:'box',physics:{mode:'kinematic'}}},
  rooms:{
    west:{cols:20,rows:12,view:'top_down',mapPosition:[0,0],entities:[{sprite:'hero',name:'Hero',player:0,x:296,y:112}],layers:[]},
    east:{cols:14,rows:8,view:'top_down',mapPosition:[20,3],entities:[{sprite:'hero',name:'Hero',player:0,x:64,y:64}],layers:[]},
  },
};
const movement=parseScript('on tick\n  if action.right then\n    velocity(240, 0)\n  elif action.left then\n    velocity(-240, 0)\n  else\n    velocity(0, 0)\n  end\nend');
const route=(target,flag='')=>({targets:[target],mode:'fixed',when:true,flag,adjacent:true});
const west=updateRoomExit(parseScript(''), 'right',route('east'));
const eastSource='# Arrival room\non init # Keep this comment\n  init_properties\n    camera_zoom(1)\n  end\nend\n\non start\n  set_room_background("#bafffe")\nend\n\non pressed.a\n  flag.back_open = true\nend\n';
const east=updateRoomExit({...parseScript(eastSource),source:eastSource},'left',route('west','back_open'));
assert.match(east.source,/on init # Keep this comment/);
assert.match(east.source,/on pressed.a\n  flag.back_open = true/);
const readPlayer=frame=>frame.actors.find(actor=>actor.player===0);
for(const returnRoute of [false,true]){
  const scripts=new Map([['hero',movement],['room:west',west],
    ['room:east',returnRoute?east:parseScript(eastSource)]]);
  const linked=await compileProject('demo',{project:placedRooms,scripts});
  assert.equal(linked.runtimeAbi,23);
  assert.deepEqual(linked.rooms.west.exits.right.seamSpan,[48,48,176]);
  assert.deepEqual(linked.rooms.west.neighbors,['east']);
  assert.deepEqual(linked.rooms.east.seams,{});
  assert.equal(Boolean(linked.rooms.east.exits.left),returnRoute);
  const clip=linked.sprites.hero.clips.default;
  clip.frames=clip.frames.map(frame=>({...frame,ms:32}));
  clip.durationMs=clip.frames.length*32;
  const game=Runtime.from_cartridge(pack(linked));
  try{
    const tick=input=>{
      const frame=decodeFrame(game.step_buttons(input));
      assert.deepEqual(frame.events.filter(event=>event.kind==='script_error'),[]);
      return frame;
    };
    let approach;
    for(let i=0;i<7;i++){
      approach=tick(8);
      assert.equal(approach.room,'west','Keep a player in the source room before 75% crosses');
    }
    assert.ok(Math.abs(readPlayer(approach).x-324)<.05,'Two thirds of the 24 px collider is outside');
    let current=tick(8);
    assert.equal(current.room,'east');
    assert.equal(current.roomSettings.background,'#bafffe','Show the destination background on the arrival frame');
    const arrivalFrame=Math.floor(Math.floor(current.tick*1000/60)/32)%clip.frames.length;
    assert.equal(readPlayer(current).image,clip.frames[arrivalFrame].image,'Keep the player animation on the arrival frame');
    assert.ok(Math.abs(readPlayer(current).y-64)<.05,'Player stays aligned across the offset seam');
    for(let i=0;i<24;i++)assert.equal(tick(4).room,'east');
    if(returnRoute){
      tick(16);
      for(let i=0;i<24;i++){current=tick(4);if(current.room==='west')break;}
      assert.equal(current.room,'west','The flag opens the reverse seam');
      assert.ok(Math.abs(readPlayer(current).y-112)<.05);
    }
  }finally{game.free();}
}
const unaligned=structuredClone(placedRooms);
unaligned.rooms.east.mapPosition=[22,3];
const draft=await compileProject('demo',{project:unaligned,scripts:new Map([['room:west',west]])});
assert.equal(draft.rooms.west.exits.right,undefined);
assert.deepEqual(draft.roomAuthoring.west.exits.right.targets,['east']);
console.log('Passed offset, one-way, and flag-gated world seams');

const momentum=parseScript(`on init
  global.seam_inits = global.seam_inits + 1
  velocity(0, 0)
end
on pressed.right
  local.moving = 42
  velocity(240, -30)
end
`);
for(const wraps of [false,true]){
  const destination=wraps?'west':'east';
  let source=updateRoomExit(parseScript(''),'right',route(destination));
  if(wraps)source=updateRoomExit(source,'left',route('west'));
  const rooms=structuredClone(placedRooms);
  rooms.variables={seam_inits:0};
  const cart=await compileProject('demo',{project:rooms,scripts:new Map([
    ['hero',momentum],['room:west',source],['room:east',parseScript(eastSource)],
  ])});
  const game=Runtime.from_cartridge(pack(cart));
  try{
    const actor=()=>decodeSave(game.save_game()).scene.actors.find(actor=>actor.player===0);
    let before;
    let crossed=false;
    for(let i=0;i<30;i++){
      const current=decodeFrame(game.step_buttons(8));
      const after=actor();
      if(wraps?before&&after.xy[0]<before.xy[0]:current.room===destination){
        assert.deepEqual(after.velocity,before.velocity,'Carry both components of momentum through the seam');
        assert.equal(after.locals.moving,'42','Keep the running player script’s local state');
        assert.equal(Number(decodeSave(game.save_game()).globals.seam_inits),1,'Do not initialize the same player twice');
        if(!wraps)assert.equal(current.roomSettings.background,'#bafffe','The destination room still starts');
        const next=readPlayer(decodeFrame(game.step_buttons(8)));
        assert.ok(next.x>after.xy[0],'Momentum keeps moving the player on the tick after crossing');
        crossed=true;
        break;
      }
      before=after;
    }
    assert.ok(crossed,'The player reached the seam');
  }finally{game.free();}
}

const unpaired=structuredClone(placedRooms);
unpaired.rooms.west.entities[0].x=160;
const fall=parseScript(`on a
  set_position(160, 199)
end
on b
  set_position(160, 201)
end
`);
const drop=updateRoomExit(parseScript(''), 'down',{...route('east','back_open'),adjacent:false});
const dropCart=await compileProject('demo',{project:unpaired,scripts:new Map([
  ['hero',fall],['room:west',drop],['room:east',parseScript(eastSource)],
])});
assert.equal(dropCart.rooms.west.exits.down.crossThrough,true);
assert.ok(dropCart.rooms.west.solids.some(solid=>solid.seamGate?.[0]==='back_open'));
for(const unlocked of [false,true]){
  const game=Runtime.from_cartridge(pack({...dropCart,flags:{back_open:unlocked}}));
  try{
    assert.equal(decodeFrame(game.step_buttons(16)).room,'west','23 of 32 px have crossed the bottom edge');
    assert.equal(decodeFrame(game.step_buttons(32)).room,unlocked?'east':'west');
  }finally{game.free();}
}

const originalBounds={cols:5,rows:5,mapPosition:[-4,6],cameraBottomInset:4,
  layers:[{cells:[[0,2,'stone',0],[1,1,'stone',1],[4,3,'stone',0],[3,4,'stone',0]]}],
  entities:[{sprite:'hero',x:12,y:27},{sprite:'hero',x:37,y:39},{sprite:'hero',name:'Outside',x:80,y:114}]};
const trimmed=resizeRoom(originalBounds,24,{left:-1,top:-1,right:-1,bottom:-1});
assert.deepEqual([trimmed.cols,trimmed.rows,trimmed.mapPosition,trimmed.cameraBottomInset],[3,3,[-3,7],2]);
assert.deepEqual(trimmed.layers[0].cells,[[0,0,'stone',1]]);
assert.deepEqual(trimmed.entities,[{sprite:'hero',name:'hero 2',x:13,y:15}]);
assert.equal(resizeRoom(originalBounds,24,{left:-5,top:0,right:0,bottom:0}),undefined);

const waterWorld=structuredClone(placedRooms);
waterWorld.tileSize=24;
waterWorld.tiles={water:sample.tiles.water};
for(const room of Object.values(waterWorld.rooms)){
  room.entities[0].x*=1.5;
  room.entities[0].y*=1.5;
}
waterWorld.rooms.east.layers=[{name:'Pond',collidable:true,cells:[[0,3,'water',0],[0,4,'water',0]]}];
const sky=parseScript(`on start
  set_room_background("#bafffe")
  set_background_gradient("radial", "smooth")
  set_gradient_focus(1, 0.1, 0.3, 0.4, "#f9f06b")
end`);
const swimmer=parseScript(formatScript(movement).replace('on tick\n',
  'on tick\n  flag.wet = tile.touching_kind(entity.id, "fluid", "any")\n'));
waterWorld.flags.wet=false;
const waterCart=await compileProject('demo',{project:waterWorld,scripts:new Map([['hero',swimmer],['room:west',west],['room:east',sky]])});
assert.ok(!waterCart.atlases.west.entries['seam/right'],'A room atlas contains only its own scenery');
assert.ok(!waterCart.rooms.west.entities.some(entity=>entity.physics?.mode==='fluid'));
const fluidRuntime=Runtime.from_cartridge(pack(waterCart));
try{
  let arrival;
  for(let i=0;i<32;i++){
    const frame=decodeFrame(fluidRuntime.step_buttons(8));
    const wet=decodeSave(fluidRuntime.save_game()).flags.includes('wet');
    if(frame.room==='east'){
      arrival=frame;
      break;
    }
    assert.equal(wet,false,'The previous room cannot sense destination fluids');
  }
  assert.equal(arrival?.roomSettings.background,'#bafffe');
  assert.equal(arrival?.roomSettings.backgroundGradient?.kind,'radial');
  fluidRuntime.step_buttons(8);
  assert.ok(decodeSave(fluidRuntime.save_game()).flags.includes('wet'));
}finally{fluidRuntime.free();}
console.log('Passed immediate destination sky and room-local fluid sensing');

const travelers=structuredClone(placedRooms);
travelers.rooms.east.entities=[];
travelers.rooms.west.entities.push({sprite:'hero',name:'Guest',x:160,y:64});
travelers.variables={initializations:0};
const gatedWest=updateRoomInit(west,[
  {op:'instance_property',instance:'Guest',name:'player',value:2},
  {op:'instance_property',instance:'Guest',name:'spawn_when_connected',value:true},
]);
const loopingEast=updateRoomExit(updateRoomExit(parseScript(''),'left',route('east')),'right',route('east'));
const journey=await compileProject('demo',{project:travelers,scripts:new Map([
  ['game',parseScript('on init\n  draw_text("score", "Score", "", "top_left", 2, 2)\nend')],
  ['room:west',{...gatedWest,events:{...gatedWest.events,start:parseScript('on start\n  draw_text("sign", "West", "", "top_left", 4, 4)\n  draw_text("score", "Local score", "", "top_left", 2, 2)\nend').events.start}}],
  ['room:east',loopingEast],
  ['hero',parseScript('on init\n  change global.initializations by 1\nend\n'+formatScript(movement))],
])});
assert.ok(journey.carryPlayers);
assert.ok(Object.keys(journey.atlases.east.entries).some(frame=>frame.startsWith('sprite/hero/')));
const travel=Runtime.from_cartridge(pack(journey));
try{
  let state=decodeFrame(travel.step_buttons(0));
  assert.ok(!state.actors.some(actor=>actor.name==='Guest'),'Keep an empty seat out of the room');
  assert.equal(state.hudText?.sign?.value,'West');
  assert.equal(state.hudText?.score?.value,'Local score','Room text can temporarily cover a Game label with the same name');
  travel.set_connected_players(3);
  state=decodeFrame(travel.step_buttons(0));
  assert.equal(state.actors.find(actor=>actor.name==='Guest')?.player,1);
  for(let i=0;i<8&&state.room==='west';i++)state=decodeFrame(travel.step_buttons(8));
  assert.equal(state.room,'east');
  assert.equal(readPlayer(state).name,'Hero');
  assert.ok(readPlayer(state).x<30,'The player arrives at the left edge of the loop room');
  assert.equal(state.viewport[0],0,'The entrance does not show the previous loop copy');
  assert.equal(state.hudText?.sign,undefined,'Room HUD text clears on a room change');
  assert.equal(state.hudText?.score?.value,'Score','Game HUD text survives a room change');
  assert.equal(state.actors.find(actor=>actor.player===1)?.name,'Guest');
  assert.equal(decodeSave(travel.save_game()).globals.initializations,'2','Keep existing players initialized across rooms');
  travel.load_game(travel.save_game());
  const restored=decodeFrame(travel.snapshot());
  assert.equal(readPlayer(restored).name,'Hero');
  assert.equal(restored.hudText?.score?.value,'Score');
  assert.equal(restored.viewport[0],0,'Saving and loading preserves the entrance view');
  let firstLap=restored;
  let crossed=false;
  for(let i=0;i<100;i++){
    const before=readPlayer(firstLap).x;
    firstLap=decodeFrame(travel.step_buttons(8));
    if(readPlayer(firstLap).x<before-100){crossed=true;break;}
  }
  assert.ok(crossed,'Arrival still allows the player to complete a lap');
  assert.ok(firstLap.viewport[0]<0,'Once on a lap the camera previews the loop naturally');
}finally{travel.free();}
console.log('Passed controller-gated placement and carrying players into an empty room');

const loopProject=structuredClone(placedRooms);
delete loopProject.rooms.east;
loopProject.tileSize=24;
loopProject.tiles={stone:sample.tiles.stone};
loopProject.rooms.west.entities[0].x=456;
loopProject.rooms.west.layers=[{collidable:true,cells:Array.from({length:20},(_,x)=>[x,8,'stone'])}];
let loopRoom=updateRoomExit(parseScript(`on start
  change global.starts by 1
  type_text("title", "Welcome to the title screen", "", "top_left", 4, 4, 8, false)
end
`),'right',route('west'));
loopRoom=updateRoomExit(loopRoom,'left',route('west'));
const loopCart=await compileProject('demo',{project:loopProject,scripts:new Map([
  ['hero',movement],['room:west',loopRoom],
])});
assert.equal(loopCart.carryPlayers,false,'A single-room title screen still supports an edge loop');
const loopRuntime=Runtime.from_cartridge(pack(loopCart));
try{
  loopRuntime.advance_buttons(0,20);
  let state=decodeFrame(loopRuntime.snapshot());
  const before=readPlayer(state);
  assert.deepEqual(state.loopAxes,[true,false]);
  assert.ok(state.viewport[0]+state.viewport[2]>loopCart.rooms.west.width,'Camera previews the repeated room before wrapping');
  const written=state.hudText?.title?.value;
  assert.ok(written);
  for(let i=0;i<20&&readPlayer(state)?.x>100;i++)state=decodeFrame(loopRuntime.step_buttons(8));
  const after=readPlayer(state);
  assert.equal(state.room,'west');
  assert.equal(after?.id,before.id);
  assert.ok(after.x<30,'The player wraps to the opposite edge');
  assert.ok(state.viewport[0]<0,'Camera keeps showing the previous repeat behind the player');
  assert.ok(state.hudText?.title?.value.startsWith(written),'The typewriter keeps its progress');
  assert.equal(decodeSave(loopRuntime.save_game()).globals.starts,'1','An edge loop does not run On start again');
  loopRuntime.load_game(loopRuntime.save_game());
  assert.equal(readPlayer(decodeFrame(loopRuntime.snapshot())).id,after.id,'Mirrored collision keeps a compatible save layout');
}finally{loopRuntime.free();}
console.log('Passed title-screen edge loops without restarting the room or HUD typing');

const changeExit=parseScript(`on pressed.a
  set_room_exit("right", "east")
end
on pressed.b
  set_room_exit("right", "")
end
`);
assert.match(formatScript(changeExit),/set_room_exit\("right", "east"\)/);
for(const authored of ['wall','locked','loop']){
  let source=changeExit;
  if(authored==='locked')source=updateRoomExit(source,'right',route('east','back_open'));
  if(authored==='loop')source=updateRoomExit(updateRoomExit(source,'right',route('west')),'left',route('west'));
  const project=structuredClone(placedRooms);
  if(authored!=='loop')project.sprites.hero.physics.mode='dynamic';
  const cart=await compileProject('demo',{project,scripts:new Map([
    ['hero',movement],['room:west',source],
  ])});
  assert.equal(cart.runtimeAbi,43);
  const drive=(game)=>{
    let current;
    for(let i=0;i<20;i++){
      current=decodeFrame(game.step_buttons(8));
      assert.deepEqual(current.events.filter(event=>event.kind==='script_error'),[]);
      if(current.room==='east')break;
    }
    return current;
  };
  const game=Runtime.from_cartridge(pack(cart));
  try{
    game.step_buttons(16);
    assert.deepEqual(decodeFrame(game.snapshot()).loopAxes,[false,false]);
    const saved=game.save_game();
    game.step_buttons(32);
    const restored=drive(game);
    assert.equal(restored.room,'west','Restoring the authored edge cancels the override');
    if(authored==='loop')assert.ok(readPlayer(restored).x<100);
    else assert.ok(readPlayer(restored).x<cart.rooms.west.width,'Restoring the wall or locked gate blocks movement');
    game.load_game(saved);
    const current=drive(game);
    assert.equal(current.room,'east','A saved override opens and redirects the edge');
    assert.ok(readPlayer(current).x<30);
    assert.ok(decodeSave(game.save_game()).scene.actors.find(actor=>actor.player===0).velocity[0]>0);
  }finally{game.free();}
}
console.log('Passed dynamic border redirects, restore, and save/load');

const exitStyle=parseScript(`on pressed.a
  set_room_exit("right", "east", false)
end
on pressed.b
  set_room_exit("right", "east", true)
end
`);
assert.match(formatScript(exitStyle),/set_room_exit\("right", "east", false\)/);
for(const withPlacement of [true,false]){
  const project=structuredClone(placedRooms);
  if(!withPlacement)project.rooms.east.entities=[];
  const cart=await compileProject('demo',{project,scripts:new Map([
    ['hero',movement],['room:west',exitStyle],
  ])});
  assert.equal(cart.runtimeAbi,44);
  const game=Runtime.from_cartridge(pack(cart));
  try{
    game.step_buttons(16);
    const save=game.save_game();
    const cross=()=>{
      let frame;
      for(let i=0;i<20;i++){
        frame=decodeFrame(game.step_buttons(8));
        assert.deepEqual(frame.events.filter(event=>event.kind==='script_error'),[]);
        if(frame.room==='east')return frame;
      }
      assert.fail('Did not cross the runtime exit');
    };
    const velocity=()=>decodeSave(game.save_game()).scene.actors.find(actor=>actor.player===0).velocity;
    game.load_game(save);
    const normal=readPlayer(cross());
    assert.deepEqual(velocity(),[0,0]);
    if(withPlacement)assert.equal(normal.x,64,'Normal entry uses the authored placement');
    game.load_game(save);
    game.step_buttons(32);
    assert.ok(readPlayer(cross()).x<30,'Seamless uses the facing edge even if the target did not change');
    assert.ok(velocity()[0]>0,'Seamless keeps horizontal momentum');
  }finally{game.free();}
}
console.log('Passed runtime exit style switching with and without a player placement');
