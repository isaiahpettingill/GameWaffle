import {actorReadings} from '../src/schema.mjs';
import {constantType} from '../src/script.mjs';
import {parseScriptValue} from '../src/wafflescript.mjs';
import {codeHelp} from './code-palette.js';
import {logicalCodeLines,toWaffleSyntax,waffleScope} from './text-syntax.js';

const identifier='(?:[A-Za-z_]\\w*|`(?:\\\\.|[^`\\\\])*`)';
const signatureStart='^\\s*(def|proc)\\s+('+identifier+')\\s*\\(';
const definition=new RegExp(signatureStart+'([^)]*)\\)');
export const routineStart=line=>new RegExp(signatureStart).test(line);
const spelling=token=>token.startsWith('`')?token.slice(1,-1).replace(/\\([`\\])/g,'$1'):token;
const variableTypes={local:'integer',local_real:'real',local_bool:'boolean',local_string:'string',
  global:'integer',global_real:'real',global_bool:'boolean',global_string:'string',flag:'boolean',
  static:'integer',static_real:'real',static_bool:'boolean',static_string:'string'};

export function helpToken(line,column){
  const groups=new RegExp('#.*|"(?:\\\\.|[^"\\\\])*"?|('+identifier+')(?:\\s*\\.\\s*('+identifier+'))?','g');
  for(const token of line.matchAll(groups)){
    if(token[1]&&column>=token.index&&column<token.index+token[0].length)return {
      start:token.index,end:token.index+token[0].length,parts:token.slice(1).filter(part=>part!==undefined).map(spelling),code:token[0],
      call:/^\s*\(/.test(line.slice(token.index+token[0].length)),
    };
  }
  return null;
}

function valueType(source){
  try{
    const value=parseScriptValue(toWaffleSyntax(source).source);
    return constantType(value)??actorReadings[value?.actor]??variableTypes[waffleScope(value?.scope)]??codeHelp.get(value?.call)?.signature?.split(' → ')[1];
  }catch{return undefined;}
}

export function symbolHelp(doc,line,token){
  const [first,member]=token.parts,name=member?first+'.'+member:first;
  const scope=waffleScope(first);
  const type=member&&!token.call?(variableTypes[scope]??(first==='entity'?actorReadings[member]:first==='text'?'string':
    ['action','button','pressed','released'].includes(first)?'boolean':undefined)):undefined;
  if(type)return {signature:token.code+': '+type};
  let activeRoutine=null,routine=null,local=null;
  for(const {raw,first:i} of logicalCodeLines(doc.toString())){
    const match=definition.exec(raw);
    if(match){
      const [,kind,rawName,params]=match;
      if(i<=line)activeRoutine={params};
      if(!member&&spelling(rawName)===first)routine={kind,rawName,params,line:i};
    }else if(i<=line&&/^\S/.test(raw)&&/^(?:on\s|end\b|})/.test(raw))activeRoutine=null;
    const declaration=new RegExp('^\\s*(const|let|global)\\s+('+identifier+')\\s*=\\s*(.*)$').exec(raw);
    if(declaration&&spelling(declaration[2])===(member??first)&&
      (first==='const'&&declaration[1]==='const'||!member&&declaration[1]==='let'&&i<=line))local=declaration[3];
  }
  if(routine){
    const docs=[];
    for(let i=routine.line-1;i>0;i--){
      const comment=/^\s*#+\s?(?!@)(.*)$/.exec(doc.line(i).text);
      if(!comment)break;
      docs.unshift(comment[1]);
    }
    return {signature:`${routine.kind} ${routine.rawName}(${routine.params.replace(/\s*\n\s*/g,' ').trim()})`,description:docs.join('\n')};
  }
  const builtin=codeHelp.get(name);
  if(builtin?.signature)return {signature:builtin.signature,description:builtin.label,group:builtin.group};
  if(!member&&activeRoutine){
    const params=new RegExp('('+identifier+')(?:\\s*:\\s*(\\w+))?','g');
    for(const param of activeRoutine.params.matchAll(params))if(spelling(param[1])===first)return {signature:token.code+': '+(param[2]??'integer')};
  }
  if(local!=null)return {signature:token.code+': '+(valueType(local)??'inferred')};
  return null;
}
