import {instanceNames} from './instances.mjs';
import {decodeWireFrame} from './frame.mjs';
import {prepareAssetUpload} from './asset-upload.mjs';
import {assetKinds} from './asset-types.mjs';
import {openAsset} from './open-asset.mjs';
import {compileShaderGraph} from './compile-shader-graph.mjs';
import {propertyAliases,validateCollections} from './collections.mjs';
import {checkUpdate,update,exportDesktop,nativeTarget} from './desktop.mjs';
import {parseScript,formatScript,locations} from './wafflescript.mjs';
import {compileScript} from './script.mjs';
import {loadModules} from './modules.mjs';
import {pack,preparePack} from './pack.mjs';
import {fileHistory} from './file-history.mjs';
import {recoveryStore} from './recovery.mjs';
import {projectStore} from './project-store.mjs';
import {projectBasename,resourceName} from './resource-name.mjs';
import {inheritGameDeclarations,initialGameScript,readGameScript,readGameScriptFile} from './game-script.mjs';
import {initialTileScript,readTileScriptFile,tileStartsAnimated} from './tile-script.mjs';
import {initialRoomScript,readRoomScriptFile,roomSettingKeys} from './room-script.mjs';
import {assemblyScriptPath,decodeScriptSource,encodeScriptSource,scriptFiles,entityScriptPath,readScriptFile,roomScriptPath,tileScriptPath} from './script-source.mjs';
import {updateRoomInit} from './room-exits.mjs';
import {initialPropertyRows} from './init-properties.mjs';
import { spawn } from 'node:child_process';
import { createServer } from 'node:http';
import { watch } from 'node:fs';
import { readFile, writeFile, rename, mkdir, unlink, mkdtemp, realpath } from 'node:fs/promises';
import { basename, dirname, extname, join, resolve } from 'node:path';
import { tmpdir } from 'node:os';
import { createHash, randomUUID } from 'node:crypto';
import { WebSocket, WebSocketServer } from 'ws';
import { compileProject, readModuleClasses, importPlaytestPlayer, previewTiles, previewRoomArt, inspectBitfont, discoverAssets, describeArt, projectPath } from './compiler.mjs';
import { encodeCbor, decodeCbor } from './cartridge.mjs';
import { initialScript,buttons,Opcodes } from './schema.mjs';
import { exportStandalone } from './web-export.mjs';
import { Runtime, initSync } from '../web-built/runtime/runtime.js';

if(process.env.GW_PARENT_PIPE){process.stdin.resume();process.stdin.once("end",()=>process.exit(0));}
const args = process.argv.slice(2);
const option = (name, fallback) => args.includes(name) ? args[args.indexOf(name)+1] : fallback;
if(!args.includes('--project') && !args.includes('--cart')){
  await (await import('./launcher.mjs')).launch(Number(option('--port','4871')),args.includes('--open'));
}else{
const root = resolve(option('--project','.'));
const cartFile = option('--cart');
const lan = args.includes('--lan');
const port = Number(option('--port','4871'));
const store = cartFile ? null : await projectStore(root);
const recover=recoveryStore(root),history=fileHistory(store);
const site = resolve('web-built/site');
let runtimeModule;
function loadRuntime() {
  return runtimeModule ??= readFile('web-built/runtime/runtime_bg.wasm')
    .then(wasm => initSync({ module: wasm }));
}

let cartridge = !cartFile && lan ? await compileProject(root,{store}) : null;
let packProject = cartridge ? preparePack(cartridge) : null;
let bytes = cartFile ? await readFile(resolve(cartFile)) : packProject?.(false);
let editorBytes;
let thumbnails = cartridge ? thumbnailData(cartridge) : null;
let previewKey = thumbnails ? thumbnailKey(thumbnails) : '';
let runtime;
try{if(bytes){await loadRuntime();runtime=createRuntime(bytes,lan?0:1);}}
catch(error){console.error('Could not load the cartridge: '+String(error?.message??error));process.exit(1);}
let clientsCart = bytes;
let mutation = Promise.resolve();
let revision = 0, sourceError = '';
let building = !cartFile && !cartridge;
let initialBuild;
const slots = Array(4).fill(null);
const connections = new Set();

function createRuntime(data,connected=1) {
  return Runtime.from_cartridge_seeded(data,undefined,connected,undefined,640,480,crypto.getRandomValues(new Uint32Array(1))[0]);
}

const local = req => ['127.0.0.1','::1','::ffff:127.0.0.1'].includes(req.socket.remoteAddress);
function sameSite(req) {
  if (!req.headers.origin) return true;
  try { return new URL(req.headers.origin).host === req.headers.host; }
  catch { return false; }
}
function send(res, status, value, type = 'application/json; charset=utf-8') {
  res.writeHead(status, { 'Content-Type': type, 'X-Content-Type-Options': 'nosniff' });
  res.end(type.startsWith('application/json') ? JSON.stringify(value) : value);
}
async function jsonBody(req,limit=2_000_000) {
  const data = [];
  let size = 0;
  for await (const chunk of req) {
    size += chunk.length;
    if (size > limit) throw Error('Request exceeds the size limit');
    data.push(chunk);
  }
  return JSON.parse(Buffer.concat(data).toString());
}
function change(fn) {
  const result = mutation.then(fn);
  mutation = result.catch(() => {});
  return result;
}
function startInitialBuild() {
  if (!building) return;
  initialBuild ??= change(() => recompile(undefined, undefined, () => {}))
    .catch(error => { sourceError = error.message; revision++; })
    .finally(() => { building = false; });
  return initialBuild;
}
function explicitBehavior(project) {
  const legacyPlayerTypes=new Set(Object.values(project.rooms??{}).flatMap(room=>
    (room.entities??[]).filter(entity=>entity.standardMovement).map(entity=>entity.sprite)));
  let migrated=false;
  for(const [id,entity] of Object.entries(project.sprites??{})){
    const previous=cartridge?.sprites[id];
    if(!previous)continue;
    if(entity.gravityMode==null){
      entity.gravityMode=previous.scriptGravity?'script':'room';
      migrated=true;
    }
    if(legacyPlayerTypes.has(id)&&entity.legacyBuiltInJump==null){
      entity.legacyBuiltInJump=!previous.scriptJump;
      migrated=true;
    }
  }
  return migrated;
}

function thumbnailData({tilePreviews,spritePreviews,sprites,coverArt}) {
  const spriteSizes=Object.fromEntries(Object.keys(spritePreviews).map(id=>[id,[sprites[id].width,sprites[id].height]]));
  return encodeCbor({tilePreviews,spritePreviews,spriteSizes,coverArt});
}
function thumbnailKey(bytes) {
  return createHash('sha256').update(bytes).digest('hex');
}

async function recompile(project, scripts, save, sourceStore=store, changedModule) {
  const next = await compileProject(root, {project,scripts,store:sourceStore,changedModule});
  const packNext = preparePack(next);
  const updated = packNext(false);
  const preview = thumbnailData(next);
  const key = thumbnailKey(preview);
  await loadRuntime();
  const simulation = createRuntime(updated);
  try {
    await save();
    cartridge = next;
    packProject = packNext;
    bytes = updated;
    editorBytes = undefined;
    thumbnails = preview;
    previewKey = key;
    revision++;
    sourceError = '';
  } finally { simulation.free(); }
}

let archiveArtDirectory;
const archiveArt = new Map();
async function editableAsset(path) {
  if(typeof path!=='string'||!(await discoverAssets(root,store)).includes(path))
    throw Error('Choose an asset from the project');
  if(!store.archive){
    const folder=await realpath(root);
    const file=await realpath(projectPath(folder,path));
    projectPath(folder,file);
    if(!assetKinds(file).length||extname(file).toLowerCase()!==extname(path).toLowerCase())
      throw Error('Choose a project asset with a matching file extension');
    return file;
  }
  if(archiveArt.has(path))return archiveArt.get(path);
  archiveArtDirectory??=await mkdtemp(join(tmpdir(),'gamewaffle-art-'));
  const directory=await mkdtemp(join(archiveArtDirectory,'edit-'));
  const file=join(directory,basename(path));
  let saved=await store.read(path),timer;
  await writeFile(file,saved,{flag:'wx'});
  const report=error=>{sourceError=path+': '+error.message;};
  const watcher=watch(directory,{persistent:false},(_,name)=>{
    if(name!==basename(file))return;
    clearTimeout(timer);
    timer=setTimeout(()=>{
      change(async()=>{
        const data=await readFile(file);
        if(saved.equals(data))return;
        if(!(await store.read(path)).equals(saved))throw Error('The project also changed this asset. Your edit is still at '+file);
        await recompile(undefined,undefined,()=>store.save([[path,data]]),{
          ...store,read:(name,encoding)=>name===path?(encoding?data.toString(encoding):data):store.read(name,encoding),
        });
        saved=data;
      }).catch(report);
    },275);
  });
  watcher.on('error',report);
  archiveArt.set(path,file);
  return file;
}

async function exportBytes(url) {
  await startInitialBuild();
  await mutation;
  if (!bytes) throw Error(sourceError || 'Project build unavailable');
  const locale = url.searchParams.get('locale');
  if (!locale || locale===cartridge?.localization.locale) return bytes;
  if (!cartridge) throw Error('Choose the export language from the source project');
  return pack(cartridge,{locale});
}
const files = { '.html':'text/html; charset=utf-8', '.js':'text/javascript; charset=utf-8',
  '.css':'text/css; charset=utf-8', '.svg':'image/svg+xml', '.png':'image/png', '.gif':'image/gif', '.cur':'image/x-icon', '.mp3':'audio/mpeg', '.ogg':'audio/ogg', '.wav':'audio/wav', '.wasm':'application/wasm', '.txt':'text/plain; charset=utf-8' };

let launcher;
const server = createServer(async (req, res) => {
  res.setHeader('Cross-Origin-Opener-Policy','same-origin');
  res.setHeader('Cross-Origin-Embedder-Policy','require-corp');
  const url = new URL(req.url, 'http://localhost');
  try {
    if(url.pathname==='/projects' && local(req)){
      launcher??=process.env.GAMEWAFFLE_LAUNCHER||(await import('./launcher.mjs')).launch(0,false);
      res.writeHead(302,{Location:new URL('/'+url.search,await launcher).href});res.end();return;
    }
    if (url.pathname === '/export.html' && req.method === 'GET') {
      return send(res, 200, await exportStandalone(await exportBytes(url)), 'text/html; charset=utf-8');
    }
    if (url.pathname === '/game.waffle' || url.pathname === '/demo.waffle'){
      res.setHeader('Cache-Control','no-store');
      return send(res,200,await exportBytes(url),'application/octet-stream');
    }
    if (url.pathname === '/lan.waffle') {
      const data = connections.size ? clientsCart : await exportBytes(url);
      return send(res, 200, data, 'application/octet-stream');
    }
    if (url.pathname.startsWith('/api/')) {
      if (cartFile || !local(req) || !sameSite(req)) return send(res, 403, {error:'The editor is available on the host computer'});
      if(url.pathname==='/api/playtest-cartridge'&&req.method==='GET'){
        await startInitialBuild();
        await mutation;
        if(!cartridge)throw Error(sourceError||'Project build unavailable');
        const query=url.searchParams;
        const draft=importPlaytestPlayer(cartridge,query.get('room'),query.get('playerRoom'),query.get('playerEntity'));
        res.setHeader('Cache-Control','no-store');
        return send(res,200,pack(draft),'application/octet-stream');
      }
      if(url.pathname==='/api/open-asset'&&req.method==='POST'){
        const contentType=req.headers['content-type']?.split(';',1)[0].trim().toLowerCase();
        if(!/^(localhost|127\.0\.0\.1|\[::1\])(?::\d+)?$/i.test(req.headers.host??'')||
          contentType!=='application/json')return send(res,403,{error:'Open project art from local Studio'});
        const {path}=await jsonBody(req,8192);
        await openAsset(await change(()=>editableAsset(path)));
        return send(res,200,{ok:true});
      }
      if(url.pathname==='/api/file-history' && req.method==='POST'){
        const {id,back}=await jsonBody(req);
        const manifestChanged=await change(()=>history.restore(id,back===true,recompile));
        return send(res,200,{ok:true,manifestChanged});
      }
      if(url.pathname.startsWith('/api/recovery/')){
        const key=decodeURIComponent(url.pathname.slice('/api/recovery/'.length));
        if(!key||key.length>250||!['GET','PUT','DELETE'].includes(req.method))throw Error('Invalid draft request');
        const value=req.method==='PUT'?await jsonBody(req,16_000_000):null;
        return send(res,200,await change(()=>recover(key,req.method,value)));
      }
      if(url.pathname==='/api/desktop' && req.method==='GET'){
        return send(res,200,await exportDesktop(await exportBytes(url),url.searchParams.get('target')??nativeTarget),'application/zip');
      }
      if(url.pathname==='/api/update' && req.method==='POST'){
        const {component,target,install}=await jsonBody(req);
        if(!install)return send(res,200,await checkUpdate(component,target));
        const info=await update(component,target);
        if(component==='studio'){
          if(process.platform==='linux' && process.env.APPIMAGE){
            const {copyFile,chmod}=await import('node:fs/promises');
            const dst=process.env.APPIMAGE,tmp=dst+'.'+randomUUID()+'.new';
            try{await copyFile(info.path,tmp);await chmod(tmp,0o755);await rename(tmp,dst);}finally{await unlink(tmp).catch(()=>{});}
          }else{
            const child=spawn(info.path,[],{detached:true,stdio:'ignore'});
            await new Promise((ok,fail)=>{child.once('spawn',ok);child.once('error',fail);});child.unref();
          }
        }
        if(component==='studio' && process.platform==='win32')res.once('finish',()=>process.exit(0));
        return send(res,200,info);
      }
      if (url.pathname === '/api/archive' && req.method === 'GET') {
        await mutation;return send(res,200,await store.exportArchive(),'application/octet-stream');
      }
      if(url.pathname==='/api/shaders/preview'&&req.method==='POST'){
        const graph=await jsonBody(req,65536);
        const {wgsl,previewSource,uniformSize,parameters,samplesScreen,fingerprint}=await compileShaderGraph(graph,{preview:true});
        return send(res,200,{wgsl,previewSource,uniformSize,parameters,samplesScreen,fingerprint,title:'Shader preview'});
      }
      if(url.pathname==='/api/shaders'&&req.method==='POST'){
        const {id,name,graph}=await jsonBody(req,65536);
        const title=typeof name==='string'?name.trim():'';
        if(!title||title.length>100)throw Error('Enter a shader name of up to 100 characters');
        const {spirv}=await compileShaderGraph(graph);
        const edited=await change(async()=>{
          const project=JSON.parse(await store.read('project.json','utf8'));
          const shaders=project.shaders??={};
          let path,pending,key=id;
          if(id!=null){
            const existing=Object.hasOwn(shaders,id)?shaders[id]:null;
            if(!existing?.graph||!/^assets\/shaders\/.+\.spv$/i.test(existing.source))
              throw Error('Choose a shader created in Studio');
            path=existing.source;
            pending=new Map([[path,Buffer.from(spirv)]]);
            project.assetInfo??={};
            project.assetInfo[path]={...project.assetInfo[path],kind:'shader',name:title};
          }else{
            const imported=await prepareAssetUpload(project,store,{kind:'shader',filename:'shader.spv',data:spirv,name:title});
            ({path,pending}=imported);
            key=Object.keys(shaders).find(id=>shaders[id].source===path);
          }
          shaders[key]={source:path,title,graph};
          pending.set('project.json',Buffer.from(JSON.stringify(project,null,2)+'\n'));
          const edit=await history.saveMany(pending,()=>recompile(project,undefined,()=>store.save([...pending])));
          return {id:key,path,edit,project,assets:await discoverAssets(root,store),art:await describeArt(root,store,project.assetInfo),
            shaderDefinitions:cartridge.shaderDefinitions,revision,previewKey};
        });
        return send(res,200,edited);
      }
      if(url.pathname==='/api/assets'&&req.method==='POST'){
        const chunks=[];let size=0;
        for await(const chunk of req){
          if((size+=chunk.length)>65*1024*1024)throw Error('Asset upload exceeds 65 MiB');
          chunks.push(chunk);
        }
        const upload=decodeCbor(Buffer.concat(chunks));
        const imported=await change(async()=>{
          const project=JSON.parse(await store.read('project.json','utf8'));
          const {path,pending,sourceStore}=await prepareAssetUpload(project,store,upload);
          const edit=await history.saveMany(pending,()=>recompile(project,undefined,()=>store.save([...pending]),sourceStore));
          return {path,edit,project,assets:await discoverAssets(root,store),art:await describeArt(root,store,project.assetInfo),
            shaderDefinitions:cartridge.shaderDefinitions,revision,previewKey};
        });
        return send(res,200,imported);
      }
      if (url.pathname === '/api/import' && req.method === 'POST') {
        const name=url.searchParams.get('name');
        const kind=url.searchParams.get('kind');
        const bitfont=kind==='font', background=kind==='background', cover=kind==='cover';
        const allowed=bitfont? /^[^\\/\x00-\x1f]+\.(yaff|ase|aseprite|png)$/i
          : background||cover? /^[^\\/\x00-\x1f]+\.(ase|aseprite|png|jpe?g)$/i : /^[^\\/\x00-\x1f]+\.(png|ase|aseprite|wav|ogg|oga|opus|qoa|mid|midi|sf2)$/i;
        if(!allowed.test(name??''))throw Error(background||cover?'Select a PNG, JPEG, or Aseprite image':'Select an image or sound file');
        const chunks=[];let size=0;
        const midiAsset=/\.(mid|midi|sf2)$/i.test(name);
        const limit=/\.sf2$/i.test(name)?64:32;
        for await(const chunk of req){if((size+=chunk.length)>limit*1024*1024)throw Error(`File exceeds ${limit} MiB`);chunks.push(chunk);}
        const group=bitfont?'fonts':background?'backgrounds':cover?'covers':/\.(wav|ogg|oga|opus|qoa|mid|midi|sf2)$/i.test(name)?'audio':kind==='tile'?'tiles':'sprites';
        let data=Buffer.concat(chunks),fontConfig;
        if(cover&&url.searchParams.get('preview')==='1'){
          const extension=extname(name).toLowerCase();
          return send(res,200,await previewRoomArt('assets/covers/preview'+extension,async()=>data),'image/png');
        }
        if(bitfont){
          ({data,fontConfig}=decodeCbor(data));
          if(!(data instanceof Uint8Array))throw Error('Choose a bitfont file');
          data=Buffer.from(data.buffer,data.byteOffset,data.byteLength);
        }
        const result=await change(async()=>{
          const files=new Map((await store.list('assets')).map(path=>[path.toLowerCase(),path]));
          const extension=extname(name);
          const filename=bitfont||background||cover||midiAsset?projectBasename(name.slice(0,-extension.length))+extension.toLowerCase():name;
          const base='assets/'+group+'/'+filename;
          if(bitfont)await inspectBitfont({...fontConfig,source:base},async()=>data);
          if(background||cover)await previewRoomArt(base,async()=>data);
          let path=base,index=0,digest;
          while(files.has(path.toLowerCase())){
            const existing=files.get(path.toLowerCase());
            if(data.equals(await store.read(existing)))return {path:existing};
            digest??=createHash('sha256').update(data).digest('hex').slice(0,12);
            const ext=extname(base);
            path=base.slice(0,-ext.length)+'-'+digest+(index?'-'+index:'')+ext;
            index++;
          }
          const edit=await history.save(path,data,async()=>{await store.save([[path,data]]);revision++;});
          return {path,edit};
        });
        return send(res,200,result);
      }
      if(url.pathname==='/api/tile-previews' && req.method==='POST'){
        const {tiles,size,assetInfo}=await jsonBody(req);
        return send(res,200,encodeCbor(await previewTiles(tiles,size,store.read,assetInfo)),'application/octet-stream');
      }
      if (url.pathname === '/api/bitfont' && req.method === 'POST') {
        return send(res,200,await inspectBitfont(await jsonBody(req),store.read));
      }
      if (url.pathname === '/api/room-art' && req.method === 'GET'){
        const path=url.searchParams.get('path'), frame=url.searchParams.get('frame');
        const project=frame===null?null:JSON.parse(await store.read('project.json','utf8'));
        return send(res,200,await previewRoomArt(path,store.read,Number(frame??0),project?.assetInfo?.[path]?.sheet),'image/png');
      }
      if (url.pathname === '/api/thumbnails' && req.method === 'GET') {
        await startInitialBuild();
        if (!thumbnails) throw Error(sourceError || 'Project previews unavailable');
        return send(res,200,thumbnails,'application/octet-stream');
      }
      if (url.pathname === '/api/preview' && req.method === 'GET') {
        await startInitialBuild();
        if (!packProject) throw Error(sourceError || 'Project preview unavailable');
        return send(res,200,editorBytes??=packProject(true),'application/octet-stream');
      }
      if (url.pathname === '/api/status' && req.method === 'GET') return send(res, 200, {revision, previewKey, sourceError, building});
      if (url.pathname === '/api/rebuild' && req.method === 'POST') {
        await change(() => recompile(undefined, undefined, () => {}));
        return send(res, 200, {ok:true});
      }
      if (url.pathname === '/api/project' && req.method === 'GET') {
        if(!building)await mutation;
        const project=JSON.parse(await store.read('project.json','utf8'));
        explicitBehavior(project);
        if(url.searchParams.has('manifest'))return send(res,200,{path:root,project,building,previewKey,assemblyScript:true});
        startInitialBuild();
        const [gameScript,assets,art]=await Promise.all([
          readGameScript(project,store.read),discoverAssets(root,store),describeArt(root,store,project.assetInfo)
        ]);
        return send(res, 200, {path:root,project, moduleTypes:project.scriptRuntime==='v3'?await readModuleClasses(root,store,store.read):{}, gameScript:gameScript&&{declarations:gameScript.declarations,constants:gameScript.constants,collections:gameScript.collections},
          shaderDefinitions:cartridge?.shaderDefinitions??{}, roomBackgrounds:cartridge?.roomPreviewBackgrounds??{}, roomAuthoring:cartridge?.roomAuthoring??{}, assets, art, revision, previewKey, building});
      }
      const roomCopy=url.pathname.match(/^\/api\/room-copy\/([a-zA-Z0-9_-]+)$/);
      if(roomCopy&&req.method==='POST'){
        const {name}=await jsonBody(req);
        const title=typeof name==='string'?name.trim():'';
        if(!title||title.length>100)throw Error('Enter a room name of up to 100 characters');
        const result=await change(async()=>{
          const source=roomCopy[1],project=JSON.parse(await store.read('project.json','utf8'));
          if(!Object.hasOwn(project.rooms,source))throw Error('Choose a room to duplicate');
          const original=project.rooms[source],id=resourceName(title,'room',[project.rooms]);
          const copy={...original,title};
          for(const key of ['mapPosition','generation','script'])delete copy[key];
          const {path,unit}=await readRoomScriptFile(source,original,store.read);
          const files=[];
          const scripts=new Map();
          if(unit){
            copy.script=roomScriptPath(id).replace(/\.ws$/,extname(path));
            if(copy.script.endsWith('.as'))files.push(...scriptFiles(copy.script,unit));else files.push([copy.script,await store.read(path)]);
            scripts.set('room:'+id,unit);
          }
          project.rooms[id]=copy;
          files.push(['project.json',JSON.stringify(project,null,2)+'\n']);
          const edit=await history.saveMany(files,()=>recompile(project,scripts,()=>store.save(files)));
          return {id,project,edit,roomAuthoring:cartridge.roomAuthoring};
        });
        return send(res,200,result);
      }
      const playerPlacement=url.pathname.match(/^\/api\/room-player\/([a-zA-Z0-9_-]+)$/);
      if(playerPlacement&&req.method==='POST'){
        const {slot,placement,index}=await jsonBody(req);
        const existing=index!=null;
        if(!Number.isInteger(slot)||slot<(existing?0:1)||slot>4||(!existing&&!placement))throw Error('Choose a player slot');
        const result=await change(async()=>{
          const id=playerPlacement[1];
          const project=JSON.parse(await store.read('project.json','utf8'));
          const room=project.rooms[id];
          if(!Object.hasOwn(project.rooms,id))throw Error('Choose a room');
          const entity=existing?room.entities?.[index]:placement;
          if(existing&&(!Number.isInteger(index)||index<0||!entity))throw Error('Choose a placed entity');
          if(!Object.hasOwn(project.sprites??{},entity.sprite))throw Error('Choose an entity type');
          const {sprite,x,y}=entity;
          const name=existing?instanceNames(room.entities)[index]:placement.name;
          if(typeof name!=='string'||!name.trim())throw Error('Name the player instance');
          const {path:oldFile,unit}=await readRoomScriptFile(id,room,store.read);
          const file=project.scriptRuntime==='v3'?assemblyScriptPath(oldFile):oldFile;
          const script=updateRoomInit(unit??initialRoomScript(room),[
            {op:'instance_property',instance:name,name:'player',value:slot},
            {op:'instance_property',instance:name,name:'spawn_when_connected',value:slot!==0},
          ],row=>row.op==='instance_property'&&row.instance===name&&['player','spawn_when_connected'].includes(row.name));
          room.entities??=[];
          if(!existing)room.entities.push({name,sprite,x,y});
          room.script=file;
          for(const key of roomSettingKeys)delete room[key];
          const files=[['project.json',JSON.stringify(project,null,2)+'\n'],
            ...scriptFiles(file,script)];
          const edit=await history.saveMany(files,()=>recompile(project,new Map([['room:'+id,script]]),()=>store.save(files)));
          return {edit,room,roomAuthoring:cartridge.roomAuthoring};
        });
        return send(res,200,result);
      }
      if (url.pathname === '/api/project' && req.method === 'PUT') {
        const project = await jsonBody(req);
        await change(async()=>{
          const old=JSON.parse(await store.read('project.json','utf8'));
          const files=[['project.json',JSON.stringify(project,null,2)+'\n']], scripts=new Map();
          for(const [id,room] of Object.entries(project.rooms??{}))if(!Object.hasOwn(old.rooms,id)&&!room.script){
            if(!/^[A-Za-z0-9_-]{1,64}$/.test(id))throw Error('Invalid room name');
            const unit=initialRoomScript(room,project.roomDefaults);
            const template=await readScriptFile(store.read,'scripts/modules/room_defaults.as','scripts/modules/room_defaults.ws');
            const configure=template.unit?.routines?.configure;
            if(Array.isArray(configure?.body)&&!configure.params.length){
              unit.imports=['room_defaults'];
              unit.events.init.push({op:'call',name:'room_defaults.configure',args:[]});
            }
            const path=project.scriptRuntime==='v3'?assemblyScriptPath(roomScriptPath(id)):roomScriptPath(id),source=encodeScriptSource(path,unit);
            if(project.scriptRuntime==='v3')room.script=path;
            scripts.set('room:'+id,unit);files.push(...scriptFiles(path,unit));
          }
          for(const [id,tile] of Object.entries(project.tiles??{}))if(!Object.hasOwn(old.tiles??{},id)&&!tile.script&&tileStartsAnimated(tile)){
            if(!/^[A-Za-z0-9_-]{1,64}$/.test(id))throw Error('Invalid tile name');
            const path=project.scriptRuntime==='v3'?assemblyScriptPath(tileScriptPath(id)):tileScriptPath(id),source=encodeScriptSource(path,initialTileScript(tile));
            if(project.scriptRuntime==='v3')tile.script=path;
            scripts.set('tile:'+id,initialTileScript(tile));files.push(...scriptFiles(path,initialTileScript(tile)));
          }
          files[0]=['project.json',JSON.stringify(project,null,2)+'\n'];
          await recompile(project,scripts,()=>store.save(files));
        });
        return send(res, 200, {ok:true,roomAuthoring:cartridge?.roomAuthoring??{}});
      }
      if(url.pathname==='/api/modules' && req.method==='GET'){
        return send(res,200,[...new Set((await store.list('scripts').catch(err=>{if(err.code==='ENOENT')return [];throw err;}))
          .map(path=>path.match(/^scripts\/modules\/([A-Za-z_]\w*)\.(?:ws|as)$/)?.[1]).filter(Boolean))].sort());
      }
      const mod=url.pathname.match(/^\/api\/module\/([A-Za-z_]\w{0,63})$/);
      if(mod){
        const legacy='scripts/modules/'+mod[1]+'.ws',asPath=assemblyScriptPath(legacy);
        const project=JSON.parse(await store.read('project.json','utf8'));
        const path=project.scriptRuntime==='v3'?asPath:legacy;
        if(req.method==='GET'){
          const {unit}=await readScriptFile(store.read,path,path===asPath?legacy:undefined);
          if(!unit)throw Error('Unknown module '+mod[1]);
          return send(res,200,unit);
        }
        if(req.method==='PUT'){
          const draft=await jsonBody(req);
          const documents=scriptFiles(path,draft),source=documents[0][1],unit=decodeScriptSource(path,source,documents[1]?.[1]);
          if(Object.keys(unit.events).length)throw Error('Modules can contain procedures and functions only');
          const edit=await change(async()=>{
            const override={...store,read:(file,encoding)=>{const doc=documents.find(([name])=>name===file);return doc?Promise.resolve(encoding?doc[1]:Buffer.from(doc[1])):store.read(file,encoding);}};
            const project=JSON.parse(await store.read('project.json','utf8'));
            if(unit.collections&&project.scriptRuntime!=='v3')throw Error('Use V3 module classes');
            const migrated=explicitBehavior(project);
            const files=[...documents,...(migrated?[['project.json',JSON.stringify(project,null,2)+'\n']]:[])];
            if(path!==legacy&&(await store.list('scripts/modules').catch(e=>{if(e.code==='ENOENT')return [];throw e;})).includes(legacy))files.push([legacy,null]);
            return history.saveMany(files,()=>recompile(project,undefined,()=>store.save(files),override,mod[1]));
          });
          return send(res,200,{ok:true,edit,source:unit.v3Source??unit.source});
        }
      }
      if(url.pathname==='/api/modules' && req.method==='POST'){
        const {imports,moduleName}=await jsonBody(req);return send(res,200,await loadModules({imports},store.read,Object.create(null),new Set(moduleName?[moduleName]:[])));
      }
      const match = url.pathname.match(/^\/api\/(script|room-script)\/([a-zA-Z0-9_-]+)$/);
      const tileMatch=url.pathname.match(/^\/api\/tile-script\/([a-zA-Z0-9_-]+)(?:\/\d{1,4})?$/);
      const isTile=Boolean(tileMatch);
      const isGame=url.pathname==='/api/game-script';
      if (match || isGame || isTile) {
        const kind=match?.[1],id=tileMatch?.[1]??match?.[2];
        const isRoom=kind==='room-script', collection=isRoom?'rooms':isTile?'tiles':'sprites';
        const scriptFile=project=>isGame?readGameScriptFile(project,store.read):
          isTile?readTileScriptFile(id,project.tiles[id],cartridge.tilePreviews[id]?.variants.length??0,store.read):
          isRoom?readRoomScriptFile(id,project.rooms[id],store.read):
          readScriptFile(store.read,project.sprites[id].script??entityScriptPath(id));
        if (req.method === 'GET') {
          if (isTile) await startInitialBuild();
          await mutation;
          const project = JSON.parse(await store.read('project.json','utf8'));
          if (!isGame&&!Object.hasOwn(project[collection]??{},id)) return send(res, 404, {error:isRoom?'Unknown room':isTile?'Unknown tile tag':'Unknown entity type'});
          const {path:file,unit:stored}=await scriptFile(project);
          const script=stored?(isGame?inheritGameDeclarations(project,stored):stored):
            isGame?initialGameScript(project):isTile?initialTileScript(project.tiles[id]):
            isRoom?initialRoomScript(project.rooms[id],project.roomDefaults):initialScript(project.sprites[id]);
          if(!stored&&!isGame&&!isTile&&!isRoom)script.events.init[0].body.unshift(...initialPropertyRows(project.sprites[id]));
          if(url.searchParams.has('debug')){
            const labels=new WeakMap();
            function index(source,name){
              const tree=parseScript(source),lines=source.split('\n');
              function visit(node){
                if(!node||typeof node!=='object')return;
                const loc=locations.get(node);
                if(loc){const line=source.slice(0,loc.from).split('\n').length;labels.set(node,{file:name,line,text:lines[line-1].trim()});}
                Object.values(node).forEach(visit);
              }
              visit(tree);return tree;
            }
            const unit=index(script.source??formatScript(script),file);
            const modules=await loadModules(unit,store.read);
            for(const name of Object.keys(modules)){
              const path='scripts/modules/'+name+'.ws';
              modules[name]=index(await store.read(path,'utf8'),path);
            }
            const names=Object.fromEntries(Object.entries(Opcodes).map(([name,id])=>[id,name]));
            Object.assign(names,{10:'constant',11:'load',12:'store',13:'calculate',14:'branch',15:'jump',16:'wait',17:'real',47:'string',48:'localized text',49:'text command',50:'entity query'});
            const events={};
            const gameUnit=isGame?unit:await readGameScript(project,store.read);
            const aliases=propertyAliases({...project.variables,...gameUnit?.declarations?.globals},
              {...project.flags,...gameUnit?.declarations?.flags},project.items);
            compileScript(unit,modules,(event,op,node)=>(events[event]??=[]).push({...labels.get(node),op:names[op]}),
              {shaders:cartridge?.shaderDefinitions,rooms:project.rooms,tiles:project.tiles??{},collections:validateCollections(gameUnit?.collections),propertyAliases:aliases,gameScript:isGame,tileScript:isTile,roomScript:isRoom||isGame,
                staticOwner:isGame?'game':(isRoom?'room:':isTile?'tile:':'entity:')+id});
            return send(res,200,events);
          }
          return send(res,200,script);
        }
        if (req.method === 'PUT') {
          const script = await jsonBody(req);
          if((script.declarations||script.collections)&&!isGame)throw Error('Move game declarations into the Game script');

          const saved=await change(async () => {
            const project = JSON.parse(await store.read('project.json','utf8'));
            if (!isGame&&!Object.hasOwn(project[collection]??{},id)) throw Error(isRoom?'Unknown room':isTile?'Unknown tile tag':'Unknown entity type');
            const migrated=explicitBehavior(project);
            const established=isGame?project.gameScript:project[collection][id].script;
            const {path:oldFile,unit:oldUnit}=await scriptFile(project);
            const v3=project.scriptRuntime==='v3',file=v3?assemblyScriptPath(oldFile):oldFile;
            if(!v3&&script.source!=null&&formatScript(parseScript(script.source))!==formatScript(script))throw Error('Text and blocks differ');
            if(isGame)project.gameScript=file;
            else if(v3||!isTile)project[collection][id].script = file;
            const roomMigrated=isRoom&&roomSettingKeys.some(key=>Object.hasOwn(project.rooms[id],key));
            if(roomMigrated)for(const key of roomSettingKeys)delete project.rooms[id][key];
            const documents=scriptFiles(file,script),data=documents[0][1],unit=decodeScriptSource(file,data,documents[1]?.[1]);
            if(isGame)for(const key of ['variables','flags','events','controls','menus','camera','minimap'])delete project[key];
            const scriptId=isGame?'game':isTile?'tile:'+id:isRoom?'room:'+id:id;
            const files=[...documents];
            if(v3&&oldFile!==file&&oldUnit&&(await store.list('scripts')).includes(oldFile))files.push([oldFile,null]);
            if(v3||isGame||migrated||roomMigrated||!isTile&&!established)files.push(['project.json',JSON.stringify(project,null,2)+'\n']);
            const edit=await history.saveMany(files,()=>recompile(project,new Map([[scriptId,unit]]),()=>store.save(files)));
            return {edit,path:file,source:unit.v3Source??unit.source};
          });
          return send(res, 200, {ok:true,...saved,roomAuthoring:cartridge?.roomAuthoring??{}});
        }
      }
      return send(res, 404, {error:'Unknown editor route'});
    }
    if (req.method !== 'GET' && req.method !== 'HEAD') return send(res, 405, {error:'Method not allowed'});
    if(cartFile&&url.pathname==='/'){
      url.searchParams.set('play','1');
      res.writeHead(302,{Location:'/player.html'+url.search});res.end();return;
    }
    const defaultPage = !local(req) ? 'player.html' : 'index.html';
    const file = url.pathname === '/' ? defaultPage : decodeURIComponent(url.pathname.slice(1));
    if (file === 'gamewaffle-player.html') return send(res,200,await readFile('web-built/standalone/gamewaffle-player.html'),files['.html']);
    if (file === 'offline.html') return send(res, 200, await readFile('web-built/standalone/player.html'), files['.html']);
    if (!['index.html','player.html'].includes(file) && !/^(assets|blockly-media)\/[\w.-]+$/.test(file))
      return send(res, 404, {error:'Page not found'});
    const payload = await readFile(projectPath(site,file));
    send(res, 200, req.method === 'HEAD' ? undefined : payload, files[extname(file)] ?? 'application/octet-stream');
  } catch (error) {
    send(res, error.code === 'ENOENT' ? 404 : 400, {error:error.message});
  }
});

if (!cartFile && !store.archive) {
  let rebuildTimer;
  const watcher = watch(root, { recursive:true, persistent:false }, (_, file) => {
    if(!file||file!=='project.json'&&!/^(assets|scripts)[\\/]/.test(file))return;
    clearTimeout(rebuildTimer);
    rebuildTimer = setTimeout(() => {
      change(() => recompile(undefined, undefined, () => {}))
        .catch(error => { sourceError = error.message; });
    }, 275);
  });
  watcher.on('error', error => { sourceError = error.message; });
}

const wss = new WebSocketServer({ noServer:true, maxPayload:4096 });
server.on('upgrade',(request,socket,head)=>{
  if (!lan || request.url !== '/lan' || !sameSite(request) || wss.clients.size >= 12) return socket.destroy();
  wss.handleUpgrade(request,socket,head,client=>wss.emit('connection',client));
});
const wsSend = (client, value) => {
  if (client.readyState === WebSocket.OPEN && client.bufferedAmount < 512_000) client.send(value);
};
const assignSeats = reply => {
  for(const state of connections){
    const before=state.slots.length;
    while(state.slots.length<state.desired){
      const id=slots.indexOf(null);
      if(id<0)break;
      slots[id]=state;
      state.slots.push(id);
    }
    if((state===reply||state.slots.length!==before)&&state.client.readyState===WebSocket.OPEN){
      state.client.send(JSON.stringify({kind:'slots',slots:state.slots}));
    }
  }
};
wss.on('connection', client => {
  if (!connections.size && bytes !== clientsCart) {
    runtime.free();
    clientsCart = bytes;
    runtime = createRuntime(clientsCart,0);
  }
  const state = { client, slots:[], desired:0, input:[{},{},{},{}], alive:true };
  connections.add(state);
  client.on('pong',()=>{ state.alive = true; });
  client.on('error',()=>client.terminate());
  client.on('message', buffer => {
    try {
      const msg = JSON.parse(buffer.toString());
      if (msg.kind === 'join') {
        state.desired = Math.min(4, Math.max(1, Number.isInteger(msg.players) ? msg.players : 1));
        while (state.slots.length > state.desired) {
          const id = state.slots.pop();
          slots[id] = null;
          state.input[id] = {};
        }
        assignSeats(state);
      } else if (msg.kind === 'input' && Array.isArray(msg.input)) {
        if(Array.isArray(msg.slots) && (msg.slots.length!==state.slots.length ||
          msg.slots.some((id,index)=>id!==state.slots[index])))return;
        for (const [index,id] of state.slots.entries()) {
          const input = msg.input[index];
          const entry = Object.fromEntries(buttons.map(button=>[button,input?.[button] === true]));
          const previous = state.input[id];
          for (const [bit,button] of buttons.entries()) {
            if (entry[button] && !previous.raw?.[button]) previous.pressed = (previous.pressed ?? 0) | (1 << bit);
          }
          previous.raw = entry;
        }
      }
    } catch { /* Ignore malformed input. */ }
  });
  client.on('close',()=>{
    for (const id of state.slots) slots[id] = null;
    connections.delete(state);
    assignSeats();
  });
});
let outgoingSounds = [], outgoingEvents = [], count = 0;
if (lan) {
  setInterval(()=>{
    if (slots.every(state=>state===null)) return;
    const input = slots.map((state, id)=>{
      const previous = state?.input[id];
      if (!previous?.raw) return {};
      const current = {...previous.raw};
      for (const [index,button] of buttons.entries()) if (previous.pressed & (1 << index)) current[button] = true;
      previous.pressed = 0;
      return current;
    });
    runtime.set_connected_players(slots.reduce((mask,state,slot)=>state?mask|(1<<slot):mask,0));
    const mask = input.reduce((bits, state, slot)=>buttons.reduce((value, button, index)=>
      state[button] ? value | (1 << (slot*8+index)) : value, bits),0) >>> 0;
    const data = decodeWireFrame(runtime.step_buttons(mask));
    outgoingSounds.push(...data.sounds);
    outgoingEvents.push(...data.events);
    if (++count % 2) return;
    data.sounds = outgoingSounds;
    data.events = outgoingEvents;
    outgoingSounds = [];
    outgoingEvents = [];
    const snapshot = encodeCbor(data);
    for (const {client} of connections) wsSend(client,snapshot);
  },1000/60);
  setInterval(()=>{
    for (const state of connections) {
      if (!state.alive) { state.client.terminate(); continue; }
      state.alive = false;
      state.client.ping();
    }
  },15000).unref();
}
server.listen(port, lan ? '0.0.0.0' : '127.0.0.1', ()=>{
  console.log(`GameWaffle listening on http://localhost:${server.address().port}`);
  if (args.includes('--open')) {
    const url = `http://127.0.0.1:${server.address().port}`;
    const browser = process.platform === 'win32' ? ['rundll32.exe','url.dll,FileProtocolHandler'] : [process.env.TERMUX_VERSION || process.platform==='android' ? 'termux-open-url' : 'xdg-open'];
    spawn(browser[0],[...browser.slice(1),url],{stdio:'ignore'}).on('error',()=>console.log(url));
  }
  if (lan) console.log('Open /player.html at this computer’s LAN address on other devices and select Join LAN.');
});

}
