const assert=require('node:assert/strict');
const {createServer}=require('node:http');
const {readFile}=require('node:fs/promises');
const {join,resolve}=require('node:path');
const {chromium}=require('playwright-core');

(async()=>{
  const [directory,emscripten,runtime]=process.argv.slice(2);
  if(!directory)throw Error('Usage: bench-web.cjs FIXTURE_DIRECTORY [EMSCRIPTEN_MODULE|-] [WAFFLE_RUNTIME_DIRECTORY]');
  const files=new Map(['integer','real','host','call0','call1','call64','input'].map(name=>[name+'.wasm',join(directory,name+'.wasm')]));
  if(emscripten&&emscripten!=='-')files.set('rv64.mjs',emscripten);
  if(runtime){
    for(const file of ['runtime.js','runtime_bg.wasm'])files.set(file,join(runtime,file));
    for(const name of ['integer','real','host'])files.set(name+'.waffle',join(directory,name+'.waffle'));
  }
  const worker=`import create from '/rv64.mjs';
    onmessage=async({data:mode})=>{
      try{
        await create({arguments:['/fixtures',mode],print:line=>postMessage({line}),printErr:line=>postMessage({line})});
        postMessage({done:true});
      }catch(error){postMessage({error:String(error)});}
    };`;
  const server=createServer(async(req,res)=>{
    const name=req.url.slice(1);
    const path=files.get(name)??(runtime&&/^snippets\/[A-Za-z0-9/_\-.]+\.js$/.test(name)&&!name.split('/').includes('..')?join(runtime,name):null);
    try{
      if(name==='favicon.ico'){res.writeHead(204).end();return;}
      const body=path?await readFile(resolve(path)):!name?'<!doctype html><title>VM microbenchmark</title>':name==='worker.mjs'?worker:null;
      if(!body){res.writeHead(404).end();return;}
      res.writeHead(200,{'Content-Type':name.endsWith('.wasm')?'application/wasm':name.endsWith('.waffle')?'application/octet-stream':name?'text/javascript':'text/html',
        'Cross-Origin-Opener-Policy':'same-origin','Cross-Origin-Embedder-Policy':'require-corp'}).end(body);
    }catch{res.writeHead(404).end();}
  });
  await new Promise(resolve=>server.listen(0,'127.0.0.1',resolve));
  let browser;
  try{
    browser=await chromium.launch({executablePath:process.env.CHROME_BIN||'/usr/bin/google-chrome',args:['--no-sandbox']});
    const page=await browser.newPage();
    page.on('console',msg=>console.log(msg.text()));
    await page.goto('http://127.0.0.1:'+server.address().port);
    console.log('Browser:',browser.version());
    const results=await page.evaluate(async({rv64,waffle})=>{
      if(!crossOriginIsolated)throw Error('Expected isolated, high-resolution timer');
      const warm=2000, ticks=40000, samples=5;
      const workloads=[['integer',64],['real',10],['host',64],['call0',0],['call1',1],['call64',64]];
      const run=(tick,held)=>{
        for(let j=0;j<warm;j++)tick();
        const durations=[];
        for(let sample=0;sample<samples;sample++){
          const begin=performance.now();
          for(let n=0;n<ticks;n++){held(n%2?0:16);tick();}
          durations.push((performance.now()-begin)*1e6/ticks);
        }
        return durations.sort((a,b)=>a-b)[2];
      };
      const compiled=await Promise.all([...workloads.map(([name])=>name),'input'].map(async name=>
        WebAssembly.compileStreaming(fetch(name+'.wasm'))));
      const lines=[];
      for(const mode of ['wasm-to-js','wasm-to-wasm']){
        const totals={};
        for(const [index,[name,count]] of workloads.entries()){
          let held=16,calls=0;
          const host=mode==='wasm-to-js'?{setHeld:value=>{held=value;},calls:()=>calls,
            input:mask=>{calls++;return held&mask;}}:new WebAssembly.Instance(compiled.at(-1)).exports;
          const {exports}=new WebAssembly.Instance(compiled[index],{host:{input:host.input}});
          const ns=run(exports.tick,host.setHeld);
          totals[name]=ns;
          const probing=name.startsWith('call');
          const expectedCalls=(probing||name==='host'?count:0)*(warm+ticks*samples);
          const expected=name==='integer'||name==='host'?7*count*(warm+ticks*samples/(name==='host'?2:1)):0;
          if(host.calls()!==expectedCalls||exports.integer()!==BigInt(expected)||
            (name==='real'&&!(exports.real()>.999&&exports.real()<=1.001)))throw Error('Direct Wasm mismatch: '+name);
          lines.push(`${mode} ${name}: ${(probing?ns:ns/count).toFixed(1)} ns/${probing?'tick':'iteration'}`);
        }
        lines.push(`${mode} host call: ${(totals.call1-totals.call0).toFixed(1)} ns single delta; ${((totals.call64-totals.call1)/63).toFixed(1)} ns/call batch slope`);
      }
      if(waffle){
        const {Runtime,initSync}=await import('/runtime.js');
        initSync({module:new Uint8Array(await fetch('runtime_bg.wasm').then(r=>r.arrayBuffer()))});
        for(const [name,count] of workloads.slice(0,3)){
          const cartridge=new Uint8Array(await fetch(name+'.waffle').then(r=>r.arrayBuffer()));
          const vm=Runtime.from_cartridge(cartridge);
          let held=16;
          const ns=run(()=>vm.advance_buttons(held,1),value=>{held=value;});
          if(name==='real'&&!vm.jit_executions())throw Error('Expected current JIT');
          lines.push(`current-waffle ${name}: ${(ns/count).toFixed(1)} ns/iteration`);
          vm.free();
        }
      }
      if(rv64)for(const mode of ['threaded','translated']){
        await new Promise(resolve=>{
          const worker=new Worker('/worker.mjs',{type:'module'});
          const finish=()=>{clearTimeout(timer);worker.terminate();resolve();};
          const timer=setTimeout(()=>{lines.push(`RV64 ${mode}: timed out (no measurements for this mode)`);finish();},12000);
          worker.onmessage=({data})=>{
            if(data.line)lines.push('RV64 '+data.line);
            if(data.error){lines.push(`RV64 ${mode}: ${data.error}`);finish();}
            if(data.done)finish();
          };
          worker.onerror=event=>{lines.push(`RV64 ${mode}: ${event.message}`);finish();};
          worker.postMessage(mode);
        });
      }
      return lines;
    },{rv64:files.has('rv64.mjs'),waffle:!!runtime});
    assert.ok(results.length>0);
    console.log(results.join('\n'));
  }finally{
    await browser?.close();
    server.close();
  }
})().catch(error=>{console.error(error);process.exitCode=1;});
