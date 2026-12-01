import assert from 'node:assert/strict';
import {readFile} from 'node:fs/promises';
import {resolve, join} from 'node:path';
import {pathToFileURL} from 'node:url';
import {compileProject} from '../src/compiler.mjs';
import {pack} from '../src/pack.mjs';
import {parseScript} from '../src/wafflescript.mjs';
import {decodeSave} from '../src/save.mjs';

const project=JSON.parse(await readFile('demo/project.json','utf8'));
const inputs=[['integer updates','change global.total by 7'],
  ['input and variable updates','if action.a\n  change global.total by 7\nend'],
  ['entity query and host command','if entity.exists(entity.id)\n  set_entity_visible(entity.id, true)\n  change global.total by 7\nend',32]];
const fixtures=[];
for(const [label,body,iterations=64] of inputs){
  const scripts=new Map(Object.keys(project.sprites).map(id=>[id,{events:{}}]));
  scripts.set('maker',parseScript('on tick\nrepeat '+iterations+'\n'+body+'\nend\nend'));
  fixtures.push([label,pack(await compileProject('demo',{project,scripts})),undefined,iterations]);
}
const realKernel=Array.from({length:15},()=> ' * 0.995 + 0.005').reduce((body,op)=>'('+body+op+')','global_real.total');
const kernelScripts=new Map(Object.keys(project.sprites).map(id=>[id,{events:{}}]));
kernelScripts.set('maker',parseScript('on tick\nrepeat 10\n global_real.total = '+realKernel+'\nend\nend'));
const kernel=pack(await compileProject('demo',{project,scripts:kernelScripts}));

// Add scripted, nonphysical actors to isolate VM and scheduler work from
// collision costs. Sample complete simulation ticks, not individual ops.
const crowdedProject=structuredClone(project);
crowdedProject.sprites.busy={...crowdedProject.sprites.maker,physics:{mode:'none'}};
crowdedProject.rooms[crowdedProject.start].entities.push(...Array.from({length:96},(_,i)=>({
  sprite:'busy',x:30+i%16*17,y:50+Math.floor(i/16)*20,
})));
const crowdedScripts=new Map(Object.keys(crowdedProject.sprites).map(id=>[id,{events:{}}]));
crowdedScripts.set('busy',parseScript(`on start
  set_entity_always_active(entity.id, true)
end
on tick
  repeat 24
    if local.counter < 1000
      change local.counter by 1
    else
      local.counter = 0
    end
  end
end`));
const crowded=pack(await compileProject('demo',{project:crowdedProject,scripts:crowdedScripts}));
let crowdedSave;
for(const root of process.argv.slice(2).length?process.argv.slice(2):['web-built/runtime']){
  const folder=resolve(root);
  const {Runtime,initSync}=await import(pathToFileURL(join(folder,'runtime.js')));
  initSync({module:await readFile(join(folder,'runtime_bg.wasm'))});
  const modes=Runtime.prototype.set_jit_enabled?[...fixtures,['real kernel, interpreter',kernel,false],['real kernel, JIT',kernel,true]]:fixtures.slice(0,2);
  for(const [label,bytes,jit,iterations=10] of modes){
    const results=[];
    for(let run=0;run<5;run++){
      const runtime=Runtime.from_cartridge(bytes);
      runtime.set_jit_enabled?.(jit??false);
      const step=runtime.advance_buttons ? ()=>runtime.advance_buttons(16,1) : ()=>runtime.step_buttons(16);
      for(let i=0;i<2000;i++)step();
      const start=performance.now();
      for(let i=0;i<15000;i++)step();
      const elapsed=performance.now()-start;
      const savedBytes=runtime.save_game();
      const saved=typeof savedBytes==='string'?JSON.parse(savedBytes):decodeSave(savedBytes);
      if(jit===undefined)assert.equal(saved.globals.total,String((2000+15000)*iterations*7));
      else{
        assert.ok(Number(saved.globals['real.total'])>.99);
        assert.equal(runtime.jit_executions()>0,jit);
      }
      results.push((elapsed*1e6)/(15000*iterations));
      runtime.free();
    }
    results.sort((a,b)=>a-b);
    console.log(`${folder} · ${label}: ${results[2].toFixed(1)} ns per loop iteration`);
  }
  const runtime=Runtime.from_cartridge(crowded);
  runtime.set_jit_enabled?.(false);
  for(let i=0;i<1000;i++)runtime.advance_buttons(0,1);
  const ticks=[];
  for(let i=0;i<3000;i++){
    const start=performance.now();
    runtime.advance_buttons(0,1);
    ticks.push(performance.now()-start);
  }
  const save=runtime.save_game();
  if(crowdedSave)assert.deepEqual(save,crowdedSave,'Crowded-room replay must match');
  crowdedSave=save;
  const actors=decodeSave(save).scene.actors.filter(actor=>actor.sprite==='busy');
  assert.equal(actors.length,96);
  assert.ok(actors.every(actor=>actor.locals.counter===String(4000*24%1001)));
  ticks.sort((a,b)=>a-b);
  console.log(`${folder} · 96 scripted actors (interpreter): p50/p95/p99 ${[.5,.95,.99].map(p=>ticks[Math.ceil(p*ticks.length)-1].toFixed(3)).join('/')} ms`);
  runtime.free();
}
