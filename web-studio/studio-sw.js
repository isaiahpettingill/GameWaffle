import init,{BrowserProject,read_project_archive,web_aot,v3_pending,v3_provide,v3_clear,v3_set_parser} from './engine/studio.js';
import * as storage from './database.js';
// Module service workers cannot use dynamic import(). The compiler is a
// separate bundle but must be a static dependency of the worker.
import {compileJob,upgradeProjectFiles,parseSourceJob} from './v3-compiler.js';

const scope=new URL(self.registration.scope);
const maxUpload=128*1024*1024;
const sessions=new Map();
const pending=new Map();
const clients=new Map();
let wasm;

self.addEventListener('install',event=>event.waitUntil(self.skipWaiting()));
self.addEventListener('activate',event=>event.waitUntil(self.clients.claim()));
self.addEventListener('fetch',event=>{
  const url=new URL(event.request.url);
  if(url.origin!==scope.origin||!url.pathname.startsWith(scope.pathname))return;
  const path=url.pathname.slice(scope.pathname.length);
  if(path==='browser-projects'||path.startsWith('p/'))event.respondWith(dispatch(event.request,url,path,event.clientId));
});

function engine(){return wasm??=init().then(result=>{v3_set_parser(job=>JSON.stringify(parseSourceJob(JSON.parse(job))));return result;}).catch(error=>{wasm=undefined;throw error;});}
function urlFor(path){return new URL(path,scope);}
function json(data,status=200){return output(JSON.stringify(data),'application/json',status);}
function output(body,type,status=200){
  return new Response(body,{status,headers:{
    'Content-Type':type,'Cache-Control':'no-store','Cross-Origin-Opener-Policy':'same-origin',
    'Cross-Origin-Embedder-Policy':'require-corp','X-Content-Type-Options':'nosniff',
  }});
}

async function staticFile(path){
  const response=await fetch(urlFor(path));
  if(!response.ok)return response;
  const headers=new Headers(response.headers);
  headers.set('Cross-Origin-Opener-Policy','same-origin');
  headers.set('Cross-Origin-Embedder-Policy','require-corp');
  return new Response(response.body,{headers});
}

function serial(id,work){
  const next=(pending.get(id)??Promise.resolve()).then(work);
  const settled=next.catch(()=>{});
  pending.set(id,settled);
  return next.finally(()=>{
    if(pending.get(id)===settled)pending.delete(id);
    trimSessions();
  });
}

async function readBytes(request,limit=maxUpload){
  const reader=request.body?.getReader();
  if(!reader)return new Uint8Array();
  const chunks=[];
  let length=0;
  while(true){
    const {value,done}=await reader.read();
    if(done)break;
    length+=value.length;
    if(length>limit){
      await reader.cancel();
      throw Error('The file exceeds the upload limit.');
    }
    chunks.push(value);
  }
  if(chunks.length===1)return chunks[0];
  const bytes=new Uint8Array(length);
  let offset=0;
  for(const chunk of chunks){bytes.set(chunk,offset);offset+=chunk.length;}
  return bytes;
}

// Serialise the synchronous Rust transaction and its async compiler preflight.
let compilation=Promise.resolve();
function compileDraft(run){
  const next=compilation.then(async()=>{
    for(let attempt=0;attempt<8;attempt++){
      let result,error;
      try{result=run();}catch(e){error=e;}
      const jobs=Object.entries(JSON.parse(v3_pending()));
      if(!jobs.length){
        if(error)throw error;
        return result;
      }
      result?.free?.();
      for(const [key,job] of jobs)v3_provide(key,await compileJob(job));
    }
    throw Error('AssemblyScript compiler did not finish the draft');
  });
  compilation=next.catch(()=>{v3_clear();});
  return next;
}
function send(project,method,path,query={},body=new Uint8Array()){
  const [status,mime,bytes]=project.request(method,path,JSON.stringify(query),body);
  return {status,mime,bytes};
}

async function library(request,url){
  if(request.method==='GET'){
    const entries=(await storage.projects()).sort((a,b)=>b.updated-a.updated);
    return json(entries.map(({id,name,updated,convertedTo,convertedFrom})=>({id,name,updated,convertedTo,convertedFrom})));
  }
  if(request.method==='DELETE'){
    const id=url.searchParams.get('id');
    if(!valid(id))return json({error:'Choose a browser project.'},400);
    await serial(id,async()=>{
      await storage.remove(id);
      release(id);
    });
    return json({ok:true});
  }
  if(request.method!=='POST')return json({error:'Method not allowed.'},405);
  if(url.searchParams.has('open')){
    const id=url.searchParams.get('open');
    if(!valid(id))throw Error('Choose a browser project.');
    const upgraded=await serial(id,()=>ensureV3(id));
    return json({url:urlFor('p/'+upgraded+'/').href});
  }
  const id=crypto.randomUUID();
  const seed=crypto.getRandomValues(new Uint8Array(32));
  let files, name;
  if(url.searchParams.has('import')){
    await engine();
    files=read_project_archive(await readBytes(request));
    const manifest=files.find(([file])=>file==='project.json')[1];
    name=JSON.parse(new TextDecoder().decode(manifest)).name??'Untitled game';
  }else{
    const form=await request.json();
    name=typeof form.name==='string'?form.name.trim():'';
    if(!name||name.length>80||/[\u0000-\u001f\u007f]/.test(name))throw Error('Enter a game name of up to 80 characters.');
    const response=await fetch(urlFor('starter-projects.json'));
    if(!response.ok)throw Error('Could not load the project templates.');
    const starters=await response.json();
    if(!Object.hasOwn(starters,form.view))throw Error('Choose a first room.');
    const starter=starters[form.view];
    const manifest=JSON.parse(starter['project.json']);
    manifest.name=name;
    manifest.saveId=id;
    starter['project.json']=JSON.stringify(manifest,null,2)+'\n';
    const text=new TextEncoder();
    files=Object.entries(starter).map(([file,value])=>[file,text.encode(value)]);
  }
  const upgrade=await upgradeProjectFiles(files);
  await storage.create({id,name,seed,revision:0,updated:Date.now(),sourceFormat:'as-sidecar-v1'},upgrade.files);
  return json({url:urlFor('p/'+id+'/').href});
}

function remember(id,project){
  sessions.set(id,project);
  trimSessions();
}

function trimSessions(){
  for(const key of sessions.keys()){
    if(sessions.size<=2)break;
    if(!pending.has(key))release(key);
  }
}

function release(id){
  sessions.get(id)?.free();
  sessions.delete(id);
}

// Never replace the existing browser project. An explicit link makes opening
// the same unchanged V2 project idempotent and keeps drafts on the original.
async function ensureV3(id){
  const info=await storage.projectInfo(id);
  if(!info)throw Error('This project is no longer in browser storage.');
  if(info.sourceFormat==='as-sidecar-v1')return id;
  const {project,files}=await storage.load(id);
  if(project.convertedTo&&project.convertedRevision===project.revision){
    const copy=await storage.projects();
    if(copy.some(p=>p.id===project.convertedTo))return project.convertedTo;
  }
  const upgrade=await upgradeProjectFiles(files);
  if(!upgrade.converted){await storage.markSourceFormat(id,project.revision);return id;}
  const target=crypto.randomUUID();
  const seed=crypto.getRandomValues(new Uint8Array(32));
  await storage.createMigration(project,{id:target,name:project.name,seed,revision:0,updated:Date.now(),convertedFrom:id,sourceFormat:'as-sidecar-v1'},upgrade.files);
  return target;
}

async function open(id){
  if(sessions.has(id)){
    const session=sessions.get(id);
    sessions.delete(id);
    sessions.set(id,session);
    return session;
  }
  await engine();
  const {project,files}=await storage.load(id);
  const session=await compileDraft(()=>new BrowserProject(files,'browser/'+id,project.seed,project.revision));
  remember(id,session);
  return session;
}

function valid(id){return typeof id==='string'&&/^[0-9a-f-]{36}$/.test(id);}
const b64=bytes=>{
  if(bytes.toBase64)return bytes.toBase64();
  let raw='';
  for(let offset=0;offset<bytes.length;offset+=8192)raw+=String.fromCharCode(...bytes.subarray(offset,offset+8192));
  return btoa(raw);
};

async function standalone(bytes){
  const response=await fetch(urlFor('player-template.html'));
  if(!response.ok)throw Error('Could not load the standalone player.');
  const template=await response.text();
  return template.replace('__GAMEWAFFLE_CARTRIDGE_BASE64__',b64(bytes))
    .replace('__GAMEWAFFLE_AOT_BASE64__',b64(web_aot(bytes)));
}

async function projectRequest(id,request,path,url,client){
  const method=request.method;
  if(path.startsWith('/api/recovery/')){
    if(!['GET','PUT','DELETE'].includes(method))return json({error:'Method not allowed.'},405);
    const key=decodeURIComponent(path.slice('/api/recovery/'.length));
    if(!key||key.length>250)return json({error:'Invalid draft request.'},400);
    const data=await storage.recovery(id,key,method,method==='PUT'?await readBytes(request,16*1024*1024):null);
    return data===null?json(method==='GET'?null:{ok:true}):output(data,'application/json');
  }
  if(method==='GET'&&path==='/api/project'&&url.searchParams.has('manifest')&&!sessions.has(id)){
    return json({path:'browser/'+id,project:await storage.manifest(id),building:true,previewKey:''});
  }
  const project=await open(id);
  const prior=project.revision();
  const tracked=clients.get(client);
  // Read-only previews can use any revision. An editor working from an older
  // manifest must reread it before applying a mutation.
  const changesProject=['PUT','DELETE'].includes(method)||method==='POST'&&
    (['/api/assets','/api/import','/api/shaders','/api/file-history'].includes(path)||
     /^\/api\/room-(copy|player)\//.test(path));
  if(changesProject&&tracked?.id===id&&tracked.revision!==prior){
    return json({error:'This project changed in another tab. Reload it before saving again.'},409);
  }
  const query=Object.fromEntries(url.searchParams);
  const maxBody=['/api/assets','/api/import'].includes(path)?65*1024*1024:32*1024*1024;
  const body=method==='GET'||method==='HEAD'?undefined:await readBytes(request,maxBody);
  const reply=await compileDraft(()=>send(project,method==='HEAD'?'GET':method,path==='/export.html'?'/game.waffle':path,query,body));
  const revision=project.revision();
  if(revision!==prior){
    try{
      await storage.save(id,prior,revision,project.take_changes(),Date.now());
    }catch(error){
      release(id);
      throw error;
    }
  }
  if(client&&reply.status===200&&(path==='/api/project'&&method==='GET'||revision!==prior)){
    clients.delete(client);
    clients.set(client,{id,revision});
    if(clients.size>32)clients.delete(clients.keys().next().value);
  }
  if(path==='/export.html'&&reply.status===200)return output(await standalone(reply.bytes),'text/html; charset=utf-8');
  return output(method==='HEAD'?null:reply.bytes,reply.mime,reply.status);
}

async function dispatch(request,url,path,client){
  try{
    if(path==='browser-projects')return await library(request,url);
    const [,id,tail]=/^p\/([^/]+)(\/.*)?$/.exec(path)??[];
    if(!valid(id))return json({error:'Choose a browser project.'},404);
    if(!tail)return Response.redirect(urlFor('p/'+id+'/'+url.search),302);
    if(tail==='/projects')return Response.redirect(urlFor('projects.html'+url.search),302);
    if(tail==='/'||tail==='/index.html'){
      return staticFile('studio.html');
    }
    if(tail==='/player.html'||tail==='/gamewaffle-player.html'||/^\/(assets|blockly-media)\/[\w.-]+$/.test(tail)){
      return staticFile(tail.slice(1));
    }
    if(tail.startsWith('/api/')||['/game.waffle','/export.html'].includes(tail)){
      return await serial(id,()=>projectRequest(id,request,tail,url,client));
    }
    return json({error:'Page not found.'},404);
  }catch(error){
    return json({error:error.message??String(error)},400);
  }
}
