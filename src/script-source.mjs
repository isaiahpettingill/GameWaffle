import JSON5 from 'json5';
import {decodeCbor,encodeCbor} from './cartridge.mjs';
import {formatScript,parseScript} from './wafflescript.mjs';
import {formatV3,parseV3,v3SourceFor,scriptConfig,stripLegacyMetadata} from './v3/source.mjs';

export const gameScriptPath='scripts/game.ws';
export const roomScriptPath=id=>`scripts/rooms/${id}.ws`;
export const entityScriptPath=id=>`scripts/sprites/${id}.ws`;
export const tileScriptPath=id=>`scripts/tiles/${id}.ws`;
export const assemblyScriptPath=path=>path.replace(/\.(ws|cbor|json5|as)$/i,'.as');
export const moduleNameFor=path=>/^scripts\/modules\/([^/]+)\.as$/.exec(path)?.[1]??'';
export const legacyScriptPath=path=>path.replace(/\.ws$/,'.cbor');

// Keep workspace positions out of the WaffleScript language and the cartridge.
const assemblyLine=/^#@assemblyscript (.*)(?:\r?\n|$)/gm;
const layoutLine=/^#@layout (.*)(?:\r?\n|$)/gm;
const textOf=data=>typeof data==='string'?data:new TextDecoder().decode(data);

export const metadataPath=path=>path+'.meta.json';
export function assemblyMetadata(path,unit){
  return {version:1,config:scriptConfig(unit,moduleNameFor(path)),layout:unit.layout??{}};
}
export function assemblyDocument(path,unit){
  const source=stripLegacyMetadata(v3SourceFor(unit,moduleNameFor(path)));
  parseV3(source,{moduleName:moduleNameFor(path),metadata:assemblyMetadata(path,unit).config});
  return source.endsWith('\n')?source:source+'\n';
}
export function scriptFiles(path,unit){
  const source=encodeScriptSource(path,unit);
  return path.endsWith('.as')?[[path,source],[metadataPath(path),JSON.stringify(assemblyMetadata(path,unit),null,2)+'\n']]:[[path,source]];
}
export function decodeScriptSource(path,data,sidecar){
  let source;
  try{
    if(path.endsWith('.as')){
      let layout;
      const input=textOf(data);
      if(sidecar!=null){
        if(typeof sidecar!=='object'||sidecar instanceof Uint8Array)sidecar=JSON.parse(textOf(sidecar));
        if(sidecar.version!==1||!sidecar.config||typeof sidecar.config!=='object')throw Error('Invalid AssemblyScript metadata');
        layout=sidecar.layout;
      }else{
        const match=/^\/\/ @gw-layout (.*)$/m.exec(input);
        if(match)layout=JSON.parse(match[1]);
      }
      // Parse the actual source. The legacy cache is never consulted.
      const parserInput=input.replace(/^[ \t]*\/\/ @gw-(?:cache|layout) .*?(?:\r?\n|$)/gm,'');
      const unit=parseV3(parserInput,{moduleName:moduleNameFor(path),metadata:sidecar?.config});
      source=stripLegacyMetadata(input);
      return {...unit,v3Source:source,sourcePath:path,...(layout&&{layout})};
    }
    if(path.endsWith('.ws')){
      let layout,v3Source;
      source=textOf(data).replace(assemblyLine,(_,value)=>{try{const text=JSON.parse(value);if(typeof text==='string'&&text.length<=256000)v3Source=text;}catch{}return '';}).replace(layoutLine,(_,value)=>{
        try{layout=JSON.parse(value);}catch{}
        return '';
      });
      return {...parseScript(source),source,sourcePath:path,...(layout&&{layout}),...(v3Source!==undefined&&{v3Source})};
    }
    const unit=path.endsWith('.json5')?JSON5.parse(textOf(data)):decodeCbor(data);
    if(!unit||typeof unit!=='object'||Array.isArray(unit))throw Error('Expected a script object');
    if(path.endsWith('.json5')){
      // Source text is an editor transport field, not part of the block tree.
      delete unit.source;
    }
    return unit;
  }catch(error){
    const line=source!=null&&Number.isInteger(error.from)?':'+source.slice(0,error.from).split('\n').length:'';
    throw Error(path+line+': '+error.message,{cause:error});
  }
}

export function encodeScriptSource(path,unit){
  const {source,...script}=unit;
  if(path.endsWith('.as'))return assemblyDocument(path,unit);
  if(path.endsWith('.ws')){
    let text=(source??formatScript(script)).replace(layoutLine,'').replace(assemblyLine,'');
    if(typeof script.v3Source==='string'&&script.v3Source.length<=256000)text+=(text&&!text.endsWith('\n')?'\n':'')+'#@assemblyscript '+JSON.stringify(script.v3Source)+'\n';
    return Object.keys(script.layout??{}).length
      ? text+(text&&!text.endsWith('\n')?'\n':'')+'#@layout '+JSON.stringify(script.layout)+'\n'
      : text;
  }
  if(path.endsWith('.json5'))return JSON5.stringify(script,null,2)+'\n';
  // Preserve the text draft for existing CBOR projects as before.
  return encodeCbor(unit);
}

export async function readScriptFile(read,path,fallback){
  for(const file of fallback?[path,fallback]:[path]){
    let data;
    try{data=await read(file);}catch(error){if(error.code==='ENOENT')continue;throw error;}
    let metadata;
    if(file.endsWith('.as'))try{metadata=await read(metadataPath(file));}catch(error){if(error.code!=='ENOENT')throw error;}
    return {path:file,unit:decodeScriptSource(file,data,metadata)};
  }
  return {path,unit:null};
}
