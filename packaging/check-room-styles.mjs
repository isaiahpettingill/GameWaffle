import assert from 'node:assert/strict';
import {readFile} from 'node:fs/promises';
import {compileProject} from '../src/compiler.mjs';
import {pack} from '../src/pack.mjs';
import {decodeCbor} from '../src/cartridge.mjs';
import {decodeFrame} from '../src/frame.mjs';
import {formatScript,parseScript} from '../src/wafflescript.mjs';
import {encodePng} from '../src/png.mjs';
import {Runtime,initSync} from '../web-built/runtime/runtime.js';

initSync({module:await readFile('web-built/runtime/runtime_bg.wasm')});
const sprite='assets/sprites/key.png';
const room=(cols,rows)=>({cols,rows,view:'top_down',entities:[],layers:[]});
const player={name:'Hero',sprite:'hero',x:48,y:96,player:0};
const marker={name:'Encounter',sprite:'bat',x:32,y:48,encounter:'den'};
const wall=cells=>[{order:2,collidable:true,cells:cells.map(([x,y])=>[x,y,'stone',0])}];
const edges=(count,x,skip=[])=>Array.from({length:count},(_,i)=>i).filter(i=>!skip.includes(i)).map(y=>[x,y]);
const ledges=(count,y,skip=[])=>edges(count,y,skip).map(([y,x])=>[x,y]);
const project={name:'Generated rooms',start:'dungeon',tileSize:16,physicsUnits:'pixels',
  camera:{resolution:[128,128]},
  sprites:{hero:{source:sprite,collider:'box',physics:{mode:'dynamic',gravity:0}},
    tall:{source:sprite,collider:'box',height:40,physics:{mode:'dynamic',gravity:0}},bat:{source:sprite},gem:{source:sprite}},
  encounters:{den:{name:'Bat den',choices:[{sprite:'bat',weight:3},{sprite:'gem',weight:1}]}},
  tiles:{stone:{source:'assets/tiles/stone.png',physics:{mode:'static'}}},
  rooms:{
    dungeon:{...room(16,12),generation:{kind:'roguelike',columns:3,rows:1,templates:[{room:'stone_room',rotations:[90]}]},entities:[player]},
    stone_room:{...room(12,16),entities:[marker],layers:[{order:2,collidable:true,cells:[[2,3,'stone',0]]}]},
    air:{...room(16,12),entities:[{...player,y:48}],layers:wall(edges(12,15,[2,3])),
      generation:{kind:'roguelike',columns:3,rows:1,templates:[{room:'sealed',weight:100},{room:'corridor',rotations:[0,90]}]}},
    tall_air:{...room(16,12),entities:[{...player,y:48,sprite:'tall'}],layers:wall(edges(12,15,[2,3])),
      generation:{kind:'roguelike',columns:2,rows:1,templates:[{room:'corridor',rotations:[90]}]}},
    sealed:{...room(16,12),layers:wall(edges(12,0))},
    corridor:{...room(12,16),layers:wall([...edges(16,0),...ledges(11,0,[1,2]).map(([x,y])=>[x+1,y]),
      ...ledges(11,15,[1,2]).map(([x,y])=>[x+1,y])])},
    course:{...room(16,12),entities:[player],generation:{kind:'scroll',direction:'right',speed:360,templates:[{room:'section'}]}},
    section:{...room(16,12),entities:[{...marker,x:100,y:35}],layers:[{order:2,collidable:true,cells:[[3,2,'stone',0]]}]},
  },
};
const scripts=new Map([['hero',parseScript(`on tick
  walk(480)
  change local.steps by 1
  global.room_number = room.instance_index()
  global.distance = room.scroll_distance()
  flag.generated = room.generated()
end
on a
  if entity.exists(entity.original_named("Encounter"))
    remove_entity(entity.original_named("Encounter"))
  end
end
`)]]);
const pixels=Buffer.alloc(16*16*4,255);
pixels[0]=0;
const store={read:(path,encoding)=>path==='assets/tiles/stone.png'?encodePng(16,16,pixels):readFile('demo/'+path,encoding)};
const compiled=await compileProject('demo',{project,scripts,store});
assert.equal(compiled.runtimeAbi,28);
const rotated=compiled.rooms['@rotate/stone_room/90'];
assert.deepEqual([rotated.cols,rotated.rows],[16,12]);
assert.deepEqual(rotated.entities.map(({x,y})=>[x,y]),[[208,32]]);
assert.ok(rotated.solids.some(({x,y})=>x===200&&y===40),'Rotate collision with the art');
assert.ok(compiled.rooms['@scroll/course/0'].solids.some(({x,y})=>x===312&&y===40),'Stream next section collision across the seam');
assert.ok(compiled.rooms['@scroll/course/0'].baked.some(layer=>layer.image.startsWith('scroll/1/')));
const cart=pack(compiled);
const open=(room,seed=123)=>Runtime.from_cartridge_seeded(cart,room,1,undefined,640,480,seed);
const snapshot=engine=>decodeFrame(engine.snapshot());
const saved=engine=>decodeCbor(engine.save_game().subarray(6));
const encounter=engine=>snapshot(engine).actors.find(actor=>actor.name==='Encounter');
const playerActor=engine=>snapshot(engine).actors.find(actor=>actor.player===0);
function inspect(engine){return decodeCbor(engine.inspect_actor(playerActor(engine).id));}
function advanceTo(engine,mask,expected){
  for(let tick=0;tick<180;tick++){
    engine.advance_buttons(mask,1);
    if(saved(engine).run_room?.index===expected)return;
  }
  assert.fail('Did not enter section '+expected);
}
let engine=open('dungeon');
assert.equal(saved(engine).run_room.index,0);
advanceTo(engine,8,1);
assert.equal(snapshot(engine).room,'@rotate/stone_room/90');
const first=encounter(engine).image;
engine.advance_buttons(16,2);
assert.equal(encounter(engine),undefined);
advanceTo(engine,8,2);
assert.ok(encounter(engine),'A new instance of the same template has its own encounter');
advanceTo(engine,4,1);
assert.equal(encounter(engine),undefined,'A cleared encounter stays cleared when backtracking');
let save=engine.save_game();engine.free();engine=open('dungeon',999);engine.load_game(save);
assert.equal(saved(engine).run_room.index,1);
assert.equal(encounter(engine),undefined);
advanceTo(engine,4,0);
assert.equal(playerActor(engine).name,'Hero');
assert.ok(Number(inspect(engine).locals.steps)>10,'The same player state crosses generated rooms');
engine.free();
engine=open('dungeon');advanceTo(engine,8,1);assert.equal(encounter(engine).image,first,'Same seed resolves the same encounter');engine.free();
const variants=new Set();
for(let seed=1;seed<=12;seed++){
  engine=open('dungeon',seed);advanceTo(engine,8,1);variants.add(encounter(engine).image);engine.free();
}
assert.equal(variants.size,2);

assert.deepEqual(compiled.rooms.air.portals[1],[[32,64]]);
assert.deepEqual(compiled.rooms.sealed.portals[0],[]);
assert.deepEqual(compiled.rooms['@rotate/corridor/90'].portals[0],[[32,64]]);
for(let seed=1;seed<=8;seed++){
  engine=open('air',seed);
  const door=snapshot(engine).shapes.find(shape=>shape.coords[0]===253);
  assert.deepEqual(door.coords.slice(0,4),[253,32,3,32]);
  advanceTo(engine,8,1);
  assert.equal(snapshot(engine).room,'@rotate/corridor/90','The blocked orientations are not eligible');
  assert.ok(Math.abs(playerActor(engine).y-48)<1,'Cross through the actual opening, not the blocked center');
  if(seed===1){
    const midRun=engine.save_game();
    engine.free();engine=open('air',999);engine.load_game(midRun);
    assert.equal(snapshot(engine).room,'@rotate/corridor/90');
  }
  advanceTo(engine,8,2);
  advanceTo(engine,4,1);
  advanceTo(engine,4,0);
  engine.free();
}

engine=open('tall_air');
assert.deepEqual(compiled.rooms.tall_air.portals[1],[[32,64]]);
assert.equal((snapshot(engine).shapes??[]).some(shape=>shape.coords[0]===253),false,'A doorway must fit the authored player');
engine.free();

engine=open('course');
assert.equal(snapshot(engine).room,'@scroll/course/0');
let last=0, rolls=0, previousX, maxSize=0;
for(let i=0;i<2400;i++){
  const frame=decodeFrame(engine.step_buttons(8));
  assert.ok(!frame.dialog,'A moving player should stay in the scroll window');
  assert.ok(!frame.events.some(event=>event.kind==='script_error'));
  const {scrollDistance}=frame.roomSettings;
  assert.ok(scrollDistance>=last);
  rolls+=Math.floor(scrollDistance/256)-Math.floor(last/256);
  last=scrollDistance;
  const hero=frame.actors.find(actor=>actor.player===0);
  const x=hero.x-frame.viewport[0];
  if(i>0)assert.ok(Math.abs(x-previousX)<=2,'No camera jump at a section seam');
  previousX=x;
  if(i%100===0)maxSize=Math.max(maxSize,engine.save_game().length);
}
assert.ok(rolls>=60);
assert.ok(maxSize<40_000,'Old section state must not grow the save');
assert.ok(Number(inspect(engine).globals.distance)>10000);
save=engine.save_game();const before=snapshot(engine);engine.free();
engine=open('course');engine.load_game(save);
assert.deepEqual(snapshot(engine).viewport,before.viewport);
assert.equal(snapshot(engine).roomSettings.scrollDistance,before.roomSettings.scrollDistance);
engine.free();
engine=open('course');
for(let i=0;i<75;i++)engine.advance_buttons(0,1);
assert.match(snapshot(engine).dialog,/Run ended/);
engine.advance_buttons(16,1);
assert.equal(snapshot(engine).roomSettings.scrollDistance,0);
engine.free();
const scripted=structuredClone(project);
scripted.sprites.hero.physics.gravity=0;
scripted.rooms.hub={...room(16,12),entities:[player]};
scripted.start='hub';
delete scripted.rooms.air.generation;
delete scripted.rooms.course.generation;
const scriptUnits=new Map([
  ['room:air',parseScript(`on init
  init_properties
    dungeon_grid(3, 1, true)
    dungeon_template("sealed", 100, 1)
    dungeon_template("corridor", 1, 3)
  end
end`) ],
  ['room:course',parseScript(`on init
  init_properties
    scroll_course("right", 360)
    scroll_section("section")
  end
end`) ],
  ['hero',parseScript(`on tick
  if room.run_seed() != 678
    walk(480)
  end
  global.run_seed = room.run_seed()
end
on a
  if room.generated()
    if room.has_door("right")
      set_dungeon_auto_doors(false)
      use_dungeon_door("right")
    end
  else
    local_string.destination = "air"
    start_room_run(local_string.destination, 2026)
  end
end
on x
  start_room_run("course", 678)
end
on b
  set_room_scroll_speed(0)
end
on menu
  set_room_scroll_speed(120)
end`) ],
]);
for(const unit of scriptUnits.values())assert.deepEqual(parseScript(formatScript(unit)),unit);
const scriptedCart=await compileProject('demo',{project:scripted,scripts:scriptUnits,store});
assert.deepEqual(scriptedCart.rooms.air.generation,compiled.rooms.air.generation);
assert.deepEqual(scriptedCart.rooms.course.generation,compiled.rooms.course.generation);
await assert.rejects(compileProject('demo',{project,scripts:scriptUnits,store}),/Settings or the Room script, not both/);
const scriptedBytes=pack(scriptedCart);
engine=Runtime.from_cartridge(scriptedBytes);
engine.advance_buttons(16,1);
assert.equal(snapshot(engine).room,'air');
engine.advance_buttons(0,1);
assert.equal(inspect(engine).globals.run_seed,'2026');
engine.advance_buttons(16,1);
assert.equal(snapshot(engine).room,'@rotate/corridor/90');
engine.advance_buttons(8,80);
assert.equal(saved(engine).run_room.index,1,'A script can disable automatic transitions');
engine.advance_buttons(16,1);
assert.equal(saved(engine).run_room.index,2,'Scripted traversal still uses the geometric link');
engine.advance_buttons(64,1);
assert.equal(snapshot(engine).room,'@scroll/course/0');
engine.advance_buttons(32,1);
const pausedAt=snapshot(engine).roomSettings.scrollDistance;
save=engine.save_game();
engine.free();
engine=Runtime.from_cartridge(scriptedBytes);
engine.load_game(save);
engine.advance_buttons(0,10);
assert.equal(snapshot(engine).roomSettings.scrollDistance,pausedAt);
assert.equal(inspect(engine).globals.run_seed,'678');
engine.advance_buttons(128,1);
const resumedAt=snapshot(engine).roomSettings.scrollDistance;
engine.advance_buttons(0,9);
assert.equal(snapshot(engine).roomSettings.scrollDistance,resumedAt+18);
engine.free();
console.log('Passed script and manifest generation parity, seeded run starts, scripted dungeon doors, and persistent scroll controls');
