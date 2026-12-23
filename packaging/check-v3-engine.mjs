import {writeFile} from 'node:fs/promises';
import {compileScript} from '../src/script.mjs';
import {compileV3} from '../src/v3/compiler.mjs';
import {pack} from '../src/pack.mjs';

const unit={routines:{finish:{params:['message','speed'],paramTypes:['string','real'],body:[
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
]}};
const program=compileScript(unit).events;
const artifact=await compileV3(unit,{engineBridge:true});
const e=artifact.manifest.events.init;
program.init.v3={wasm:artifact.wasm,entry:e.entry,states:e.states,export:e.export,imports:artifact.manifest.imports};
const cart={name:'V3 engine integration',runtimeAbi:48,start:'test',atlas:[],atlases:[],audio:{},camera:{},
  sprites:{hero:{clips:{},physics:{mode:'dynamic',gravity:0},width:8,height:8,layer:0,animation:'default',team:0,program}},
  rooms:{test:{title:'Test',cols:16,rows:16,size:16,width:256,height:256,gravity:0,entities:[{sprite:'hero',x:48,y:48,player:0}],solids:[],blockers:[]}}};
await writeFile(process.argv[2]??'/tmp/gamewaffle-v3.waffle',pack(cart));
