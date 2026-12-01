import assert from 'node:assert/strict';
import {mkdir,writeFile,readFile} from 'node:fs/promises';
import {join,resolve} from 'node:path';
import {pathToFileURL} from 'node:url';
import {compileProject} from '../../src/compiler.mjs';
import {pack} from '../../src/pack.mjs';
import {parseScript} from '../../src/wafflescript.mjs';
import {decodeCbor} from '../../src/cartridge.mjs';

const real=Array.from({length:15},()=> ' * 0.995 + 0.005')
  .reduce((body,op)=>'('+body+op+')','global_real.total');
const workloads=[['integer',64,'change global.total by 7'],['real',10,'global_real.total = '+real],
  ['host',64,'if action.a then\n    change global.total by 7\n  end']];
const [directory,wasm]=process.argv.slice(2);
if(!directory)throw Error('Usage: node experiments/riscv-vm/fixtures.mjs FIXTURE_DIRECTORY [WASM_RUNTIME_DIRECTORY]');
await mkdir(directory,{recursive:true});
const project={name:'RV64 benchmark',start:'one',rooms:{one:{cols:16,rows:12,view:'top_down',layers:[],entities:[]}}};
const fixtures=[];
const probes=[0,1,64].map(count=>['call'+count,count,'if action.a then\n  end']);
for(const [name,iterations,body] of [...workloads,...probes]){
  const source=`on tick\n  repeat ${iterations}\n    ${body}\n  end\nend\n`;
  const parsed=parseScript(source);
  const compiled=await compileProject('demo',{project,scripts:new Map([['game',parsed]])});
  const cartridge=pack(compiled);
  await Promise.all([
    writeFile(join(directory,name+'.json'),JSON.stringify(parsed)),
    writeFile(join(directory,name+'.ws'),source),
    writeFile(join(directory,name+'.waffle'),cartridge),
  ]);
  if(!name.startsWith('call'))fixtures.push({name,iterations,cartridge});
}
if(wasm){
  const {Runtime,initSync}=await import(pathToFileURL(resolve(wasm,'runtime.js')));
  initSync({module:await readFile(resolve(wasm,'runtime_bg.wasm'))});
  const warmup=2000,ticks=40000,count=5;
  for(const {name,iterations,cartridge} of fixtures){
    for(const jit of name==='real'?[false,true]:[false]){
      const start=performance.now(),runtime=Runtime.from_cartridge(cartridge);
      runtime.set_jit_enabled(jit);
      runtime.advance_buttons(16,1);
      const startup=performance.now()-start;
      for(let i=1;i<warmup;i++)runtime.advance_buttons(16,1);
      const results=[];
      for(let i=0;i<count;i++){
        const begin=performance.now();
        for(let tick=0;tick<ticks;tick++)runtime.advance_buttons(tick%2===0?16:0,1);
        results.push((performance.now()-begin)*1e6/(ticks*iterations));
      }
      results.sort((a,b)=>a-b);
      const globals=decodeCbor(runtime.inspect_actor(0)).globals;
      if(name==='real')assert.ok(Number(globals['real.total'])>.999&&Number(globals['real.total'])<=1.001);
      else assert.equal(Number(globals.total),7*iterations*(warmup+ticks*count/(name==='host'?2:1)));
      assert.equal(runtime.jit_executions()>0,jit);
      runtime.free();
      console.log(`${name} ${jit?'waffle-jit':'waffle-vm'} ${results[2].toFixed(1)} ns/iteration · ${startup.toFixed(1)} ms startup`);
    }
  }
}
