// V3's only engine capability registry. The existing Blockly schema is the
// source of names, choices and argument order; no independent API catalogue.
import {Blocks, actorReadings, reporters, entityQueries} from '../schema.mjs';

export const scalar = Object.freeze({integer:'i64',real:'f64',boolean:'bool',string:'string'});
export const scopeType = scope => scope.endsWith('_real')?'real':scope.endsWith('_bool')||scope==='flag'?'boolean':scope.endsWith('_string')?'string':'integer';
export const inputType = type => Array.isArray(type)||['text','tile','string'].includes(type)?'string':type==='entity'?'integer':type==='number'||type==='numeric'?'numeric':type;
export const commands = Object.fromEntries(Object.entries(Blocks).map(([name,[,fields]])=>[name,fields.map(([key,type,defaultValue,optional])=>({key,type:key==="entity"?"integer":inputType(type),defaultValue,optional:optional==='optional'}))]));
export const queries = Object.fromEntries([
  ...Object.entries(actorReadings).map(([name,type])=>['actor.'+name,{type,args:[]}]),
  ...Object.entries(reporters).map(([name,[,,type,args]])=>[name,{type:inputType(type),args:args.map(([type])=>inputType(type))}]),
  ...Object.entries(entityQueries).map(([name,[,type,args]])=>['entity.'+name,{type:inputType(type),args:args.map(([type])=>inputType(type))}]),
  ['inventory.length',{type:'integer',args:['string']}],
  ['inventory.type',{type:'string',args:['string','integer']}],
  ['inventory.has',{type:'boolean',args:['string','integer','string']}],
  ['inventory.get',{type:'value',args:['string','integer','string']}],
  ['array.length',{type:'integer',args:['string']}],
  ['array.at',{type:'value',args:['string','integer']}],
  ...['button','action','pressed','released'].map(name=>[name,{type:'boolean',args:['string']}])
]);
export const identifier = name=>typeof name==='string'&&/^[A-Za-z_][A-Za-z0-9_]{0,63}$/.test(name);
export const zero = type=>({integer:0n,real:0,boolean:false,string:''})[type];

export const receiverParams=['__gw_inventory','__gw_self'];
export const isInstanceMethod=r=>r?.params?.[0]===receiverParams[0]&&r.params[1]===receiverParams[1];
