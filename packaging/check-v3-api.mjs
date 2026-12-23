import {Blocks,reporters,entityQueries,actorReadings} from '../src/schema.mjs';
import {compileScript} from '../src/script.mjs';
import assert from 'node:assert/strict';
import {validateCollections} from '../src/collections.mjs';
import {lowerV3,compileV3} from '../src/v3/compiler.mjs';
const types={integer:'global',real:'global_real',boolean:'global_bool',string:'global_string',numeric:'global'};
const all=[...Object.entries(Blocks).map(([op,[,fields]])=>[op,{op,...Object.fromEntries(fields.map(([k,,v])=>[k,v]))}]),...Object.entries(reporters).map(([name,[,,type,args]])=>[name,{op:'set',scope:types[type],name:'x',value:{call:name,args:args.map(([,v])=>v)}}]),...Object.entries(entityQueries).map(([name,[,type,args]])=>['entity.'+name,{op:'set',scope:types[type],name:'x',value:{call:'entity.'+name,args:args.map(([,v])=>v)}}]),...Object.entries(actorReadings).map(([name,type])=>['actor.'+name,{op:'set',scope:types[type],name:'x',value:{actor:name}}])];

for(const [name,type,args] of [
 ['inventory.length','integer',['backpack']],['inventory.type','string',['backpack',1]],
 ['inventory.has','boolean',['backpack',1,'effect']],['inventory.get','integer',['backpack',1,'amount']],
 ['array.length','integer',['scores']],['array.at','integer',['scores',1]]
])all.push([name,{op:'set',scope:types[type],name:'x',value:{call:name,args}}]);
const metadata=new Set(['instance_property','layer_property','room_exit','alternate_exit','dungeon_grid','dungeon_template','scroll_course','scroll_section']);
const collections=validateCollections({types:{item:{amount:{type:'integer',default:1},effect:{type:'effect'}},effect:{strength:{type:'real',default:{real:1}}}},inventories:{backpack:['item']},arrays:{scores:'integer'}});
const fixtures={draw_hud_sprite:{sprite:'hero'},draw_background_sprite:{sprite:'hero'},emit_event:{event:'signal'},emit_event_with_entity:{event:'signal'}};
const registry={collections,gameScript:true,roomScript:true};
let count=0;
const batches=[[],[]];
for(const [name,block] of all){
 if(metadata.has(name))continue;
 Object.assign(block,fixtures[name]);
 if(name==='tile.touching'){block.value.args[0]=1;block.value.args[1]='floor';}
 const unit={events:{tick:[block]}};
 // Tile and entity context must not be forced for unrelated APIs.
 const context=/^inventory[._]|^array[._]/.test(name)?registry:undefined;
 try{
  compileScript(unit,{},undefined,context);
  const result=lowerV3(unit,{engineBridge:true,registry:context});
  assert(result.manifest.events.tick||name==='init_properties');
  batches[context?1:0].push(block);
  count++;
 }catch(error){throw new Error(name+': '+error.message,{cause:error});}
}
for(const [index,blocks] of batches.entries()){
 const artifact=await compileV3({events:{tick:blocks}},{engineBridge:true,registry:index?registry:undefined});
 assert(WebAssembly.validate(artifact.wasm));
}
console.log('V3 API parity: '+count+' schema block/reporter cases compiled to WASM; '+metadata.size+' compile-time metadata blocks excluded.');
