import {zipSync,unzipSync} from 'fflate';
import {scriptFiles,assemblyScriptPath,decodeScriptSource,metadataPath} from '../script-source.mjs';
import {normalizeV3Routines} from './routines.mjs';
import {withModuleClasses,validateCollections} from '../collections.mjs';
import {readGameScriptFile,initialGameScript,inheritGameDeclarations} from '../game-script.mjs';
import {readRoomScriptFile} from '../room-script.mjs';
import {readTileScriptFile} from '../tile-script.mjs';

// Pure project conversion. No writes until all source files have converted.
export async function convertV2(store){
  const files=new Map(await Promise.all((await store.list()).map(async path=>[path,await store.read(path)])));
  const project=JSON.parse(await store.read('project.json','utf8'));
  if(project.scriptRuntime==='v3')throw Error('Project already uses V3');
  const pending=new Map(), used=new Set();
  function add(path,unit,old=path){
    if(!unit)return;
    if(pending.has(path))throw Error('Conflicting script destination: '+path);
    pending.set(path,unit);used.add(old);
  }
  const game=await readGameScriptFile(project,store.read);
  const gamePath=assemblyScriptPath(game.path);
  const unit=game.unit?inheritGameDeclarations(project,game.unit):initialGameScript(project);
  project.gameScript=gamePath;
  add(gamePath,unit,game.path);
  for(const [id,room] of Object.entries(project.rooms??{})){
    const source=await readRoomScriptFile(id,room,store.read);
    if(source.unit){room.script=assemblyScriptPath(source.path);add(room.script,source.unit,source.path);}
  }
  for(const [id,tile] of Object.entries(project.tiles??{})){
    const variants=[...files.keys()].map(p=>p.match(/^scripts\/tiles\/([^/]+)\/(\d+)\.cbor$/)).filter(m=>m?.[1]===id);
    const count=Math.max(0,...variants.map(m=>Number(m[2])+1));
    if(count>4096)throw Error('Too many legacy tile variants: '+id);
    const source=await readTileScriptFile(id,tile,count,store.read);
    if(source.unit){tile.script=assemblyScriptPath(source.path);add(tile.script,source.unit,source.path);}
    for(const m of variants)used.add(m[0]);
  }
  for(const sprite of Object.values(project.sprites??{})){
    if(!sprite.script)continue;
    const old=sprite.script;sprite.script=assemblyScriptPath(old);
    add(sprite.script,decodeScriptSource(old,await store.read(old),files.get(metadataPath(old))),old);
  }
  for(const [path,data] of files){
    if(used.has(path)||!/^scripts\/.*\.(ws|cbor|json5|as)$/.test(path))continue;
    const target=assemblyScriptPath(path);
    // Legacy backups of a referenced script are superseded by the active copy.
    if(pending.has(target)){used.add(path);continue;}
    add(target,decodeScriptSource(path,data,files.get(metadataPath(path))),path);
  }
  const types=unit.collections?.types??{};
  if(Object.keys(types).length){
    unit.collections={...unit.collections,types:{}};
    for(const [name,fields] of Object.entries(types)){
      const path='scripts/modules/'+name+'.as', module=pending.get(path)??{events:{}};
      if(module.collections?.types?.[name])throw Error('Object type conflicts with module '+name);
      module.collections={types:{[name]:fields},inventories:{},arrays:{}};
      pending.set(path,module);
    }
  }
  const classes=Object.fromEntries([...pending].flatMap(([path,script])=>{
    const name=/^scripts\/modules\/([^/]+)\.as$/.exec(path)?.[1];
    return name&&script.collections?.types?.[name]?[[name,script.collections.types[name]]]:[];
  }));
  validateCollections(withModuleClasses(unit.collections,classes));
  for(const [path,script] of pending){
    try{
      const normalized=normalizeV3Routines(script);
      // Recreate from blocks, not a legacy draft of another language.
      delete normalized.v3Source;
      const documents=scriptFiles(path,normalized);
      decodeScriptSource(path,documents[0][1],documents[1][1]);
      for(const [file,document] of documents)files.set(file,new TextEncoder().encode(document));
    }catch(error){throw Error(path+': '+error.message,{cause:error});}
  }
  for(const path of used)if(!pending.has(path))files.delete(path);
  project.scriptRuntime='v3';
  files.set('project.json',new TextEncoder().encode(JSON.stringify(project,null,2)+'\n'));
  return files;
}

// Shared adapter for the browser project store, desktop WebView and build tools.
export async function upgradeProjectFiles(entries){
  const files=new Map(entries);
  const decoder=new TextDecoder();
  let bytes=0;
  if(files.size>8192)throw Error('Project has too many files');
  for(const [path,data] of files){
    if(typeof path!=='string'||/[\\:\0]/.test(path)||path.split('/').some(part=>!part||part==='.'||part==='..'))throw Error('Invalid project path');
    if(!(data instanceof Uint8Array))throw Error('Expected project file bytes');
    if((bytes+=data.byteLength)>128*1024*1024)throw Error('Project exceeds 128 MiB');
  }
  const read=async(path,encoding)=>{
    if(!files.has(path))throw Object.assign(Error('Missing project file '+path),{code:'ENOENT'});
    return encoding?decoder.decode(files.get(path)):files.get(path);
  };
  const manifest=JSON.parse(await read('project.json','utf8'));
  if(manifest.scriptRuntime==='v3'){
    // Convert existing V3 comment documents when imported or explicitly migrated.
    let converted=false;
    for(const [path,data] of [...files])if(path.endsWith('.as')&&/^\s*\/\/ @gw-(?:config|layout|cache) /m.test(decoder.decode(data))){
      converted=true;
      const unit=decodeScriptSource(path,data,files.get(metadataPath(path)));
      for(const [file,document] of scriptFiles(path,unit))files.set(file,new TextEncoder().encode(document));
    }
    return {files:[...files],converted};
  }
  if(manifest.scriptRuntime!=null&&manifest.scriptRuntime!=='v2')throw Error('Unsupported scripting runtime: '+manifest.scriptRuntime);
  const converted=await convertV2({list:async()=>[...files.keys()],read});
  bytes=0;
  if(converted.size>8192)throw Error('Converted project has too many files');
  for(const data of converted.values())if((bytes+=data.byteLength)>128*1024*1024)throw Error('Converted project exceeds 128 MiB');
  return {files:[...converted],converted:true};
}

export async function migrateArchive(bytes){
  if(bytes.byteLength>128*1024*1024)throw Error('Project archive exceeds 128 MiB');
  let total=0,count=0;
  const entries=Object.entries(unzipSync(bytes,{filter:file=>{
    if(file.name.endsWith('/'))return false;
    if(++count>8192||(total+=file.originalSize)>128*1024*1024)throw Error('Project archive exceeds its limits');
    return true;
  }}));
  const result=await upgradeProjectFiles(entries);
  return zipSync(Object.fromEntries(result.files),{level:4});
}
