import {decodeFrame,decodeWireFrame} from '../src/frame.mjs';
import {decodeSave} from '../src/save.mjs';
import assert from 'node:assert/strict';
import {readFile} from 'node:fs/promises';
import {compileProject} from '../src/compiler.mjs';
import {pack} from '../src/pack.mjs';
import {formatScript,parseScript} from '../src/wafflescript.mjs';
import {Runtime,initSync} from '../web-built/runtime/runtime.js';

const demo=JSON.parse(await readFile('demo/project.json','utf8'));
const project={name:'Entity clone checks',start:'yard',tileSize:24,sprites:{hero:{...demo.sprites.maker,
  script:undefined,projectile:undefined,physics:{mode:'sensor',health:12}}},rooms:{
  yard:{cols:16,rows:12,entities:[{sprite:'hero',name:'Original',player:0,x:80,y:90}]},
  next:{cols:16,rows:12,entities:[{sprite:'hero',name:'New original',player:0,x:80,y:90}]},
}};
const hero=parseScript(`on init
  delete_clone()
  change global.initializations by 1
  flip_sprite_y(true)
  if flag.clone_on_init
    clone_entity(entity.id)
  end
end

on a
  local.points = 41
  clone_entity(entity.id)
  global.copy = entity.last_clone
  global.copied_immediately = entity.integer(entity.last_clone, "points")
  assign_entity_player(entity.last_clone, 2)
  local.points = 99
end

on clone
  change global.clones_started by 1
  global.copied_on_start = local.points
  global.parent = entity.clone_source
  local.points = 42
  set_position(entity.x + 50, entity.y)
  wait(2)
  ask("Close this prompt when the owner goes away")
  delete_clone()
  global.ran_after_delete = 1
end

on tick
  if entity.is_clone
    change global.clone_ticks by 1
  end
end
`);
const game=parseScript(`on tick
  if pressed.b
    clone_entity(entity.find("Original"))
  end
  if pressed.x
    set_display_resolution(320, 180)
  end
  if pressed.right
    room("next")
  end
  global.game_clone_result = entity.last_clone
end
`);
assert.deepEqual(parseScript(formatScript(hero)),hero);
const scripts=new Map([['hero',hero],['game',game]]);
await assert.rejects(compileProject('demo',{project,scripts:new Map([...scripts,['room:yard',parseScript('on clone\nend')]])}),/When cloned/);
const cartridge=await compileProject('demo',{project,scripts});
assert.equal(cartridge.runtimeAbi,23);

initSync({module:await readFile('web-built/runtime/runtime_bg.wasm')});
const runtime=Runtime.from_cartridge(pack(cartridge));
const step=(buttons=0)=>{
  const snapshot=decodeFrame(runtime.step_buttons(buttons));
  assert.deepEqual(snapshot.events.filter(event=>event.kind==='script_error'),[]);
  return snapshot;
};
const globals=()=>decodeSave(runtime.save_game()).globals;
try{
  const initial=step();
  const original=initial.actors.find(actor=>actor.name==='Original');
  const baseline=runtime.save_game();
  assert.equal(globals().initializations,'1');

  let clone=step(16).actors.find(actor=>actor.cloneOf===original.id);
  assert.equal(clone.x,original.x);
  assert.equal(clone.y,original.y);
  assert.equal(clone.flip_y,true);
  assert.equal(clone.name,undefined);
  assert.equal(clone.player,1);
  assert.equal(globals().copied_immediately,'41');
  assert.equal(globals().clones_started,undefined);
  assert.equal(globals().clone_ticks,undefined);

  runtime.load_game(runtime.save_game());
  clone=step().actors.find(actor=>actor.cloneOf===original.id);
  assert.equal(clone.x,original.x+50);
  assert.equal(globals().clones_started,'1');
  assert.equal(globals().copied_on_start,'41');
  assert.equal(globals().parent,String(original.id));
  assert.equal(globals().clone_ticks,'1');
  assert.equal(decodeWireFrame(runtime.inspect_actor(original.id)).locals.points,'99');
  assert.equal(decodeWireFrame(runtime.inspect_actor(clone.id)).locals.points,'42');

  runtime.load_game(runtime.save_game());
  assert.ok(step().actors.some(actor=>actor.id===clone.id));
  const removed=step();
  assert.ok(!removed.actors.some(actor=>actor.id===clone.id));
  assert.ok(!removed.dialog);
  assert.equal(globals().initializations,'1');
  assert.equal(globals().clones_started,'1');
  assert.equal(globals().ran_after_delete,undefined);

  assert.equal(step(32).actors.find(actor=>actor.cloneOf===original.id).player,null);
  assert.ok(Number(globals().game_clone_result)>0);
  assert.equal(step(8).room,'next');
  assert.ok(!step().actors.some(actor=>actor.cloneOf));
  assert.equal(globals().game_clone_result,undefined);

  assert.deepEqual(step(64).gameSettings.display.resolution,[320,180]);
  runtime.load_game(baseline);
  assert.equal(decodeFrame(runtime.snapshot()).gameSettings?.display,undefined);
}finally{runtime.free();}
const initClone=await compileProject('demo',{project:{...project,flags:{clone_on_init:true}},scripts});
const initialized=Runtime.from_cartridge(pack(initClone));
try{
  assert.ok(decodeFrame(initialized.step_buttons(0)).actors.some(actor=>actor.cloneOf));
  assert.equal(decodeSave(initialized.save_game()).globals.clone_ticks,undefined);
  initialized.step_buttons(0);
  assert.equal(decodeSave(initialized.save_game()).globals.clone_ticks,'1');
}finally{initialized.free();}

const selectionProject=structuredClone(project);
selectionProject.sprites.hero.components=['enemy'];
const selections=parseScript(`proc count_member(member)
  if entity.exists(member) then
    change global.members by 1
  end
end

on a
  local.original = entity.original_named("Original")
  clone_entity(local.original)
  global.first = entity.last_clone
  clone_entity(global.first)
  global.second = entity.last_clone
  global.nearest_any = entity.nearest_tagged("enemy", 200, "all")
  move_entity(global.first, -20, 0)
  global.nearest_after_move = entity.nearest_tagged("enemy", 200, "all")
  global.nearest_original = entity.nearest_tagged("enemy", 200, "non_clones")
  global.nearest_clone = entity.nearest_tagged("enemy", 200, "clones")
  for each entity with_tag("enemy", "all")
    count_member(each.entity)
    if each.entity == local.original then
      clone_entity(local.original)
      continue
    end
  end
  for each entity of_type("hero", "non_clones")
    for each entity clones_of(global.first)
      global.nested = each.entity
    end
    global.outer = each.entity
  end
  for each entity clones_of(local.original)
    global.direct = each.entity
    break
  end
end

on b
  for each entity of_type("hero", "clones")
    wait(2)
    global.after_wait = each.entity
    change global.resumed by 1
  end
end

on x
  room("next")
end
`);
assert.deepEqual(parseScript(formatScript(selections)),selections);
const selectionCart=await compileProject('demo',{project:selectionProject,scripts:new Map([['game',selections]])});
assert.equal(selectionCart.runtimeAbi,27);
const queryRuntime=Runtime.from_cartridge(pack(selectionCart));
const queryGlobals=()=>decodeSave(queryRuntime.save_game()).globals;
try{
  const initial=decodeFrame(queryRuntime.step_buttons(0));
  const original=String(initial.actors.find(actor=>actor.name==='Original').id);
  queryRuntime.step_buttons(16);
  const selected=queryGlobals();
  assert.equal(selected.nearest_any,original);
  assert.equal(selected.nearest_after_move,selected.first);
  assert.equal(selected.nearest_original,original);
  assert.equal(selected.nearest_clone,selected.first);
  assert.equal(selected.members,'3','new clones inside the loop are beyond its starting cursor limit');
  assert.equal(selected.nested,selected.second);
  assert.equal(selected.outer,original);
  assert.equal(selected.direct,selected.first);
  queryRuntime.step_buttons(32);
  const waiting=queryRuntime.save_game();
  queryRuntime.load_game(waiting);
  queryRuntime.step_buttons(0);
  queryRuntime.step_buttons(0);
  assert.equal(queryGlobals().after_wait,selected.first);
  assert.equal(queryGlobals().resumed,'1');
  queryRuntime.load_game(waiting);
  assert.equal(decodeFrame(queryRuntime.step_buttons(64)).room,'next');
  queryRuntime.step_buttons(0);
  for(let tick=0;tick<8;tick++)queryRuntime.step_buttons(0);
  assert.equal(queryGlobals().after_wait,undefined,'an iteration cannot reuse an entity ID after a room change');
  assert.equal(queryGlobals().resumed,'1','the group stops advancing when the room changes');
}finally{queryRuntime.free();}

const playerProject=structuredClone(project);
playerProject.rooms.yard.entities.push(
  {sprite:'hero',name:'Second',player:1,x:110,y:90},
  {sprite:'hero',name:'NPC',x:135,y:90},
  {sprite:'hero',name:'Fourth',player:3,x:160,y:90},
);
const playerLoop=parseScript(`on tick
  global.visits = 0
  global.last_player = 0
  for each player
    if each.entity == entity.original_named("Original") then
      continue
    end
    change global.visits by 1
    global.last_player = each.entity
  end
end
`);
assert.deepEqual(parseScript(formatScript(playerLoop)),playerLoop);
const playerCart=await compileProject('demo',{project:playerProject,scripts:new Map([['game',playerLoop]])});
assert.equal(playerCart.runtimeAbi,33);
const players=Runtime.from_cartridge(pack(playerCart));
try{
  const stepPlayers=mask=>{
    players.set_connected_players(mask);
    const frame=decodeFrame(players.step_buttons(0));
    assert.deepEqual(frame.events.filter(event=>event.kind==='script_error'),[]);
    const {visits,last_player}=decodeSave(players.save_game()).globals;
    return {frame,visits:visits??'0',last_player};
  };
  let current=stepPlayers(0b0101);
  assert.equal(current.visits,'0','a connected slot with no entity and the NPC are skipped');
  current=stepPlayers(0b1111);
  assert.equal(current.visits,'2');
  assert.equal(current.last_player,String(current.frame.actors.find(actor=>actor.name==='Fourth').id));
  current=stepPlayers(0b0011);
  assert.equal(current.visits,'1');
  assert.equal(current.last_player,String(current.frame.actors.find(actor=>actor.name==='Second').id));
}finally{players.free();}
console.log('Passed cloning, entity and player loops, and save and room transition behavior');
