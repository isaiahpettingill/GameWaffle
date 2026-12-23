import JSON5 from 'json5';
import {decodeCbor,encodeCbor} from './cartridge.mjs';
import {formatScript,parseScript} from './wafflescript.mjs';
import {formatV3,parseV3,v3SourceFor} from './v3/source.mjs';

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

// FNV-1a detects stale editor caches (not an authenticity/signature check).
export function sourceFingerprint(source){
  let h=2166136261;for(const byte of new TextEncoder().encode(source))h=Math.imul(h^byte,16777619)>>>0;
  return h.toString(16).padStart(8,'0');
}
export function assemblyDocument(path,unit){
  const moduleName=moduleNameFor(path);
  let source=v3SourceFor(unit,moduleName).replace(/^\/\/ @gw-(?:cache|layout) .*\r?\n?/gm,'');
  if(!/^\s*\/\/ @gw-config /m.test(source)){
    const config=formatV3(unit,moduleName).split('\n').find(line=>line.startsWith('// @gw-config '));
    source=source.trimEnd()+'\n'+config+'\n';
  }
  if(!source.endsWith('\n'))source+='\n';
  const tree=parseV3(source,{moduleName});
  return source+'// @gw-cache '+JSON.stringify({version:1,fingerprint:sourceFingerprint(source),tree})+'\n'+
    (Object.keys(unit.layout??{}).length?'// @gw-layout '+JSON.stringify(unit.layout)+'\n':'');
}
export function decodeScriptSource(path,data){
  let source;
  try{
    if(path.endsWith('.as')){
      let cache,layout;
      source=textOf(data).replace(/^\/\/ @gw-(cache|layout) (.*)(?:\r?\n|$)/gm,(_,kind,value)=>{
        if(kind==='cache')cache=JSON.parse(value);else layout=JSON.parse(value);return '';
      });
      const unit=parseV3(source,{moduleName:moduleNameFor(path)});
      // The JS compiler always reparses source; the Rust compiler requires
      // the cache. Reject mismatch so the two paths cannot diverge silently.
      if(cache&&(cache.version!==1||cache.fingerprint!==sourceFingerprint(source)||formatV3(cache.tree,moduleNameFor(path))!==formatV3(unit,moduleNameFor(path))))throw Error('AssemblyScript block cache is stale; resave the source in Studio');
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
    return {path:file,unit:decodeScriptSource(file,data)};
  }
  return {path,unit:null};
}
