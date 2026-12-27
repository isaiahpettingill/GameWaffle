import {formatName,routineNameError,scriptNameError,scopes} from '../src/script.mjs';
import {logicalCodeLines,waffleScope} from './text-syntax.js';

const tokensFor=line=>[...line.matchAll(/#[^\n]*|"(?:\\.|[^"\\\n])*"?|`(?:\\.|[^`\\\n])*`|[A-Za-z_]\w*|\S/g)]
  .filter(token=>!token[0].startsWith('#')).map(token=>{
    const code=token[0],quoted=code.startsWith('`')&&code.length>1;
    const name=quoted?code.slice(1,-1).replace(/\\([`\\])/g,'$1'):/^[A-Za-z_]\w*$/.test(code)?code:null;
    return {code,name,quoted,from:token.index,to:token.index+code.length};
  });

export function quotedIdentifierAt(line,column){
  return tokensFor(line).find(token=>token.quoted&&column>=token.from&&column<=token.to)??null;
}

function symbolIndex(source){
  const symbols=new Map(),declared=new Set();
  let offset=0,routine='';
  for(const {raw:line} of logicalCodeLines(source)){
    const tokens=tokensFor(line),[lead,second]=tokens,start=offset;
    offset+=line.length+1;
    const routineHeader=['def','proc'].includes(lead?.code)&&second?.name!=null&&tokens[2]?.code==='(';
    if(routineHeader)routine='parameters:'+start;
    else if(/^\S/.test(line)&&['on','object','enum','bitflags','import','use','const','global','flag','event','inventory','array','end','}'].includes(lead?.code))routine='';
    let parameterList=routineHeader;
    for(const [i,token] of tokens.entries()){
      if(parameterList&&token.code===')')parameterList=false;
      if(token.name===null)continue;
      const prev=tokens[i-1]?.code,before=tokens[i-2]?.code,next=tokens[i+1]?.code;
      let scope;
      if(prev==='.'){
        const ns=waffleScope(before);
        if(scopes.includes(ns))scope=ns;
        else if(ns==='const')scope='constant';
      }else if(next==='('){
        scope='routine';
        if(routineHeader&&i===1)declared.add(scope+'\0'+token.name);
      }else if(i===1&&lead?.code==='const'){
        scope='constant';declared.add(scope+'\0'+token.name);
      }else if(routine&&next!=='.'){
        scope=routine;
        if(parameterList&&(prev==='('||prev===','))declared.add(scope+'\0'+token.name);
      }
      if(!scope)continue;
      const key=scope+'\0'+token.name;
      if(!symbols.has(key))symbols.set(key,{key,scope,name:token.name,tokens:[]});
      symbols.get(key).tokens.push({...token,from:start+token.from,to:start+token.to});
    }
  }
  return {symbols,declared};
}

function canRename(symbol,declared,moduleScript){
  if(symbol.scope==='routine'&&moduleScript)return false; // Public module calls can live in other files.
  return symbol.scope.startsWith('local')||symbol.scope==='static'||symbol.scope.startsWith('static_')||declared.has(symbol.key);
}

export function underscoreName(name){
  const normalized=name.normalize('NFKD').replace(/\p{M}/gu,'').replace(/[^A-Za-z0-9_]+/g,'_').replace(/^_+|_+$/g,'');
  return normalized?/^\d/.test(normalized)?'_'+normalized:normalized:null;
}

const editsFor=(symbol,name)=>symbol.tokens.map(({from,to})=>({from,to,insert:formatName(name,symbol.scope==='routine'||symbol.scope.startsWith('parameters:'))}));

export function identifierRename(source,position,moduleScript){
  const {symbols,declared}=symbolIndex(source);
  const symbol=[...symbols.values()].find(({tokens})=>tokens.some(token=>token.quoted&&position>=token.from&&position<=token.to));
  if(!symbol||!canRename(symbol,declared,moduleScript))return null;
  return {name:symbol.name,changes(name){
    if(name===symbol.name)return [];
    const error=(symbol.scope==='routine'?routineNameError:scriptNameError)(name);
    if(error)throw Error(error);
    if(symbols.has(symbol.scope+'\0'+name))throw Error('That name is already used in this scope.');
    return editsFor(symbol,name);
  }};
}

export function normalizeIdentifiers(source,moduleScript){
  const {symbols,declared}=symbolIndex(source),used=new Set(symbols.keys()),edits=[];
  for(const symbol of symbols.values()){
    if(!symbol.tokens.some(token=>token.quoted&&/\s/.test(token.name))||!canRename(symbol,declared,moduleScript))continue;
    const base=underscoreName(symbol.name);
    if(!base)continue;
    let name=base;
    for(let i=2;used.has(symbol.scope+'\0'+name)||symbol.scope==='routine'&&routineNameError(name);i++){
      const suffix='_'+i;name=base.slice(0,64-suffix.length)+suffix;
    }
    used.add(symbol.scope+'\0'+name);
    edits.push(...editsFor(symbol,name));
  }
  return edits.sort((a,b)=>a.from-b.from);
}
