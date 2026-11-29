import {initialPropertyRows} from './init-properties.mjs';
import {decodeCbor} from './cartridge.mjs';
import {formatScript} from './wafflescript.mjs';

export const tileScriptPath=id=>`scripts/tiles/${id}.cbor`;
export const tileTagFlags=tag=>tag?.split(':').slice(1)??[];

export function tileStartsAnimated(tile){
  const flags=tileTagFlags(tile.tag);
  return flags.includes('animated')||flags.includes('fluid')&&!flags.includes('inert');
}

export function initialTileScript(tile){
  const animated=tileStartsAnimated(tile);
  const body=initialPropertyRows(tileTagFlags(tile.tag).includes('inert')?{...tile,physics:{mode:'none'}}:tile,true);
  if(animated)body.push({op:'set_tile_playback',mode:'loop'});
  return {events:{init:[{op:'init_properties',body}]}};
}

export async function readTileScript(id,tile,variantCount,read){
  const load=async path=>{
    const data=await read(path).catch(error=>{if(error.code!=='ENOENT')throw error;});
    if(data!=null)return decodeCbor(data);
  };
  const shared=await load(tileScriptPath(id));
  if(shared)return shared;
  let seed;
  let first;
  for(let variant=0;variant<variantCount;variant++){
    const legacy=await load(`scripts/tiles/${id}/${variant}.cbor`);
    if(!legacy)continue;
    first??=legacy;
    seed??=formatScript(initialTileScript(tile));
    if(formatScript(legacy)!==seed)return legacy;
  }
  return first;
}
