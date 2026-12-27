import {Blocks,commandScopeError,entityQueries,reporters} from '../src/schema.mjs';
import {formatScriptValue} from '../src/wafflescript.mjs';
import {groups,commandStyles} from './block-groups.js';
import {codeName} from './text-syntax.js';

const title=(label,names=[])=>label.replace(/%(\d+)/g,(_,index)=>names[index-1]?.replaceAll('_',' ')??'…').replace(/\s+/g,' ').trim();
const literal=value=>formatScriptValue(value??null);
const typeLabel=type=>Array.isArray(type)?type.join(' | '):type==='entity'?'entity ID':type;
const commandRows=Object.entries(Blocks).filter(([id])=>Object.hasOwn(commandStyles,id)).map(([id,[label,args]])=>({
  id,name:codeName(id),group:commandStyles[id],label:title(label,args.map(([key])=>key)),statement:true,
  signature:codeName(id)+'('+args.map(([key,type,,optional])=>`${key}${optional?'?':''}: ${typeLabel(type)}`).join(', ')+')',
  code:codeName(id)+'('+args.filter(([, , ,optional])=>optional!=='optional').map(([, ,fallback])=>literal(fallback)).join(', ')+')',
}));
const expressions=[...Object.entries(reporters).map(([id,[group,label,result,args]])=>({id,group,label,result,args})),
  ...Object.entries(entityQueries).map(([id,[label,result,args]])=>({id:'entity.'+id,group:'entities',label,result,args}))];
const reporterRows=expressions.map(({id,group,label,args,result})=>({id,name:id,group,label:title(label),statement:false,
  signature:id+'('+args.map(([type])=>typeLabel(type)).join(', ')+') → '+result,
  code:id+'('+args.map(([,fallback])=>literal(fallback)).join(', ')+')'}));
const controls=[
  {id:'if',name:'if',group:'control',label:'If',statement:true,code:'if true {\n  \n}'},
  {id:'while',name:'while',group:'control',label:'While',statement:true,code:'while true {\n  \n}'},
  {id:'wait',name:'wait',group:'control',label:'Wait for ticks',statement:true,code:'wait(1)'},
  {id:'wait_seconds',name:'wait_seconds',group:'control',label:'Wait for seconds',statement:true,code:'wait_seconds(1)'},
  {id:'grounded',name:'entity.grounded',group:'motion',label:'Touching ground',statement:false,code:'entity.grounded'},
];
const rows=[...controls,...commandRows,...reporterRows];
export const codeHelp=new Map(rows.flatMap(row=>[[row.id,row],[row.name,row]]));
export const codeGroups=new Map([...codeHelp].map(([name,row])=>[name,row.group]));
export const paletteRows=scope=>rows.filter(row=>{
  if(row.id==='entity.on_tile_top')return scope.tileScript;
  if(!Object.hasOwn(Blocks,row.id))return true;
  return !commandScopeError(row.id,scope);
});
// Same hues, lightened for readable text on the editor's dark background.
export const categoryColor=group=>{
  const color=(groups[group]?.color??'#808080').slice(1);
  return '#'+[0,2,4].map(index=>Math.round(parseInt(color.slice(index,index+2),16)*.52+255*.48).toString(16).padStart(2,'0')).join('');
};
export const snippetDragType='application/x-gamewaffle-code';
export const statementDragType='application/x-gamewaffle-statement';