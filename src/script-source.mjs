import JSON5 from 'json5';
import {decodeCbor,encodeCbor} from './cartridge.mjs';
import {formatScript,parseScript} from './wafflescript.mjs';

export const gameScriptPath='scripts/game.ws';
export const roomScriptPath=id=>`scripts/rooms/${id}.ws`;
export const entityScriptPath=id=>`scripts/sprites/${id}.ws`;
export const tileScriptPath=id=>`scripts/tiles/${id}.ws`;
export const legacyScriptPath=path=>path.replace(/\.ws$/,'.cbor');

// Keep workspace positions out of the WaffleScript language and the cartridge.
const assemblyLine=/^#@assemblyscript (.*)(?:\r?\n|$)/gm;
const layoutLine=/^#@layout (.*)(?:\r?\n|$)/gm;

export function decodeScriptSource(path,data){
  let source;
  try{
    if(path.endsWith('.ws')){
      let layout,v3Source;
      source=data.toString().replace(assemblyLine,(_,value)=>{try{const text=JSON.parse(value);if(typeof text==='string'&&text.length<=256000)v3Source=text;}catch{}return '';}).replace(layoutLine,(_,value)=>{
        try{layout=JSON.parse(value);}catch{}
        return '';
      });
      return {...parseScript(source),source,sourcePath:path,...(layout&&{layout}),...(v3Source!==undefined&&{v3Source})};
    }
    const unit=path.endsWith('.json5')?JSON5.parse(data.toString()):decodeCbor(data);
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
