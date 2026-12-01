import {initialPropertyRows} from './init-properties.mjs';
import {tileScriptPath,legacyScriptPath,readScriptFile} from './script-source.mjs';
import {formatScript} from './wafflescript.mjs';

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

export async function readTileScriptFile(id,tile,variantCount,read){
  const preferred=tile.script??tileScriptPath(id);
  const shared=await readScriptFile(read,preferred,tile.script?undefined:legacyScriptPath(preferred));
  if(shared.unit||tile.script)return shared;
  let seed;
  let first;
  for(let variant=0;variant<variantCount;variant++){
    const {unit:legacy}=await readScriptFile(read,`scripts/tiles/${id}/${variant}.cbor`);
    if(!legacy)continue;
    first??=legacy;
    seed??=formatScript(initialTileScript(tile));
    if(formatScript(legacy)!==seed)return {path:preferred,unit:legacy};
  }
  return {path:preferred,unit:first??null};
}

export async function readTileScript(...args){
  return (await readTileScriptFile(...args)).unit;
}
