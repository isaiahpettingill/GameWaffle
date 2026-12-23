// Build a small playable V3 cartridge with the project's existing demo art.
import {compileProject} from '../src/compiler.mjs';
import {pack} from '../src/pack.mjs';
import {readFile,writeFile} from 'node:fs/promises';
const demo=JSON.parse(await readFile('demo/project.json','utf8'));
const {source,width,height}=demo.sprites.maker;
const project={
  name:'V3 WASM Playground',start:'room',tileSize:24,scriptRuntime:'v3',
  sprites:{hero:{source,width,height,animation:'idle',physics:{mode:'dynamic',density:1,gravity:0}}},
  tiles:{},rooms:{room:{title:'WASM playground',cols:16,rows:10,view:'top_down',background:'#233449',entities:[{sprite:'hero',x:192,y:120,player:0}],layers:[]}}
};
const velocity=(x,y)=>({op:'velocity',x,y});
const move=(button,x,y)=>({op:'if',condition:{button},body:[velocity(x,y)]});
const hero={events:{tick:[velocity(0,0),move('left',-4,0),move('right',4,0),move('up',0,-4),move('down',0,4)],a:[{op:'change',scope:'global',name:'score',value:1}]}};
const game={collections:{arrays:{scores:'integer'}},events:{init:[{op:'set',scope:'global',name:'score',value:0},{op:'array_append',array:'scores',value:7},{op:'set',scope:'global',name:'collection_check',value:{call:'array.at',args:['scores',1]}}]}};
const cart=await compileProject('demo',{project,scripts:new Map([['game',game],['hero',hero]])});
await writeFile(process.argv[2]??'web-built/v3-playground.waffle',pack(cart));
