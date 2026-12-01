import assert from 'node:assert/strict';
import {readFile} from 'node:fs/promises';
import {resolve} from 'node:path';
import {pathToFileURL} from 'node:url';
import {compileProject} from '../src/compiler.mjs';
import {pack} from '../src/pack.mjs';
import {parseScript} from '../src/wafflescript.mjs';

const args=process.argv.slice(2);
const reporters=args.includes('--reporters');
const paths=args.filter(arg=>arg!=='--reporters');
const project=JSON.parse(await readFile('demo/project.json','utf8'));
project.sprites.busy={...project.sprites.maker,physics:{mode:'none'}};
project.rooms[project.start].entities.push(...Array.from({length:96},(_,i)=>({
  sprite:'busy',x:30+i%16*17,y:50+Math.floor(i/16)*20,
})));
const scripts=new Map(Object.keys(project.sprites).map(id=>[id,{events:{}}]));
// A bounded integer recurrence with state carried across ticks. The branch
// and update run with physics disabled for these actors; rendering is excluded.
const expression=Array.from({length:8},(_,i)=>i+7)
  .reduce((value,i)=>reporters
    ? `(((${value} + entity.id) ^ local.offset) + global.bonus) & 32767`
    : `(((${value} + ${i}) * 3) ^ ${i*13}) & 32767`,'local.phase');
if(reporters)scripts.set('game',parseScript('global bonus = 7'));
scripts.set('busy',parseScript(`on start
  set_entity_always_active(entity.id, true)
  ${reporters?'local.offset = entity.id * 3':''}
end
on tick
  repeat 10
    if (${expression}) >= 0
      local.phase = (${expression})
    end
  end
end`));
const bytes=pack(await compileProject('demo',{project,scripts}));
const percentile=(values,p)=>values.slice().sort((a,b)=>a-b)[Math.ceil(values.length*p)-1];
let reference;
for(const path of paths.length?paths:['web-built/runtime']){
  const folder=resolve(path);
  const {Runtime,initSync}=await import(pathToFileURL(resolve(folder,'runtime.js')));
  initSync({module:await readFile(resolve(folder,'runtime_bg.wasm'))});
  const timings=[[],[]];
  for(let run=0;run<4;run++)for(const jit of run%2?[true,false]:[false,true]){
    const start=performance.now();
    const runtime=Runtime.from_cartridge(bytes);
    const startup=performance.now()-start;
    runtime.set_jit_enabled(jit);
    for(let i=0;i<400;i++)runtime.advance_buttons(0,1);
    const samples=[];
    for(let i=0;i<1200;i++){
      const beginning=performance.now();
      runtime.advance_buttons(0,1);
      samples.push(performance.now()-beginning);
    }
    const save=runtime.save_game();
    if(reference)assert.deepEqual(save,reference);
    reference=save;
    timings[Number(jit)].push([startup,percentile(samples,.5),percentile(samples,.99),runtime.jit_executions()]);
    runtime.free();
  }
  for(const [index,values] of timings.entries()){
    const [startup,median,tail,count]=values[0].map((_,i)=>percentile(values.map(row=>row[i]),.5));
    console.log(`${folder} · ${reporters?'reporter-heavy':'arithmetic'} · JIT ${index?'on':'off'}: startup ${startup.toFixed(2)} ms, tick p50/p99 ${median.toFixed(3)}/${tail.toFixed(3)} ms, ${count} compiled regions`);
  }
}
