import assert from 'node:assert/strict';
import {formatScript} from '../src/wafflescript.mjs';
import {writeFile} from 'node:fs/promises';
import {compileScript} from '../src/script.mjs';
import {compileV3} from '../src/v3/compiler.mjs';
import {parseV3,formatV3} from '../src/v3/source.mjs';
import {withModuleClasses,validateCollections} from '../src/collections.mjs';
import {pack} from '../src/pack.mjs';

const Item=parseV3(`export class Item {
  value: i64 = 3;
  add(amount: i64): void {
    gw.wait(2);
    this.value += amount;
  }
  read(): i64 {
    let value = this.value;
    if (value < 0) { return 0; }
    return value;
  }
  factorial(n: i64): i64 {
    if (n <= 1) { return 1; }
    return n * this.factorial(n - 1);
  }
}`,{moduleName:'Item'});
assert.deepEqual(parseV3(formatV3(Item,'Item'),{moduleName:'Item'}).routines,Item.routines);
Item.source='\n\n'+formatScript(Item);
Item.sourcePath='scripts/modules/Item.ws';
const modules={Item};
const collections=validateCollections(withModuleClasses({inventories:{bag:['Item']}},{Item:Item.collections.types.Item}));
const registry={collections,v3:true};
const unit={imports:['Item'],routines:{finish:{params:['message','speed'],paramTypes:['string','real'],body:[
  {op:'wait',ticks:1},
  {op:'set',scope:'global_string',name:'message',value:{param:'message'}},
  {op:'velocity',x:{param:'speed'},y:0},
  {op:'return'}
]}},events:{init:[
  {op:'set',scope:'global',name:'score',value:0},
  {op:'repeat',times:3,body:[
    {op:'change',scope:'global',name:'score',value:1},
    {op:'wait',ticks:2}
  ]},
  {op:'call',name:'finish',args:['Ready',{real:1.25}]},
  {op:'let',name:'base',value:2},
  {op:'for_range',name:'i',first:3,last:1,step:-1,body:[
    {op:'match',subject:{param:'i'},arms:[
      {patterns:[2],body:[{op:'continue'}]},
      {patterns:null,body:[{op:'change',scope:'global',name:'range_total',value:{calc:'add',left:{param:'base'},right:{param:'i'}}}]}
    ]}
  ]},
  {op:'for_entity',by:'of_type',match:'hero',clones:'all',body:[
    {op:'set',scope:'global',name:'iterator_id',value:{selectedEntity:true}}
  ]},
  {op:'inventory_append',inventory:'bag',object_type:'Item'},
  {op:'inventory_append',inventory:'bag',object_type:'Item'},
  {op:'inventory_set',inventory:'bag',index:2,property:'value',value:10},
  {op:'set',scope:'global',name:'method_wait',value:1},
  {op:'call',name:'Item.add',args:['bag',2,7]},
  {op:'set',scope:'global',name:'instance_result',value:{call:'Item.read',args:['bag',1]}},
  {op:'set',scope:'global',name:'recursive_result',value:{call:'Item.factorial',args:['bag',1,6]}},
],tick:[
  {op:'if',condition:{calc:'equal',left:{scope:'global',get:'method_wait'},right:1},body:[
    {op:'inventory_remove',inventory:'bag',index:1},
    {op:'set',scope:'global',name:'method_wait',value:0}
  ]}
]}};
const program=compileScript(unit,modules,undefined,registry).events;
for(const event of Object.keys(program)){
  const artifact=await compileV3(unit,{engineBridge:true,modules,registry,eventFilter:event,owner:'entity:hero'});
  const e=artifact.manifest.events[event];
  assert.equal(e.debug.length,e.states);
  assert(e.debug.every(s=>s.line>0));
  if(event==='init')assert(e.debug.some(s=>s.file===Item.sourcePath.replace('.ws','.as')&&s.op==='wait'&&s.text.includes('gw.wait')));
  program[event].v3={wasm:artifact.wasm,entry:e.entry,states:e.states,export:e.export,imports:artifact.manifest.imports,debug:e.debug};
}
const cart={name:'V3 engine integration',runtimeAbi:48,gameProgram:{},initialGlobals:{},collections,start:'test',atlas:[],atlases:[],audio:{},camera:{},
  sprites:{hero:{clips:{},physics:{mode:'dynamic',gravity:0},width:8,height:8,layer:0,animation:'default',team:0,program}},
  rooms:{test:{title:'Test',cols:16,rows:16,size:16,width:256,height:256,gravity:0,entities:[{sprite:'hero',x:48,y:48,player:0}],solids:[],blockers:[]}}};
await writeFile(process.argv[2]??'/tmp/gamewaffle-v3.waffle',pack(cart));
