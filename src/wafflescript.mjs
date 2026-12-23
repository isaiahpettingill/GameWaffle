import {Blocks,Events,controlTransfers,cloneScopes,entityGroups,entityQueryAliases,entityQueryFor,inputEvent,receivedEvent,timerEvent,controllerEvent,roomTrackCommands} from './schema.mjs';
import {binaryMath, conditionalBranches, constantType, formatName, formatParameters, parameterSignature, routineNameError, scopes, scriptNameError, unaryMath, variableName} from './script.mjs';
import {validResourceText} from './resource-tables.mjs';

const symbols = {or:'or',and:'and','==':'equal','!=':'not_equal','<':'less','<=':'less_equal','>':'greater','>=':'greater_equal','+':'add','-':'subtract','*':'multiply','/':'divide','%':'remainder','//':'integer_divide','&':'bit_and','|':'bit_or','^':'bit_xor','<<':'shift_left','>>':'shift_right'};
const precedence = {or:1,and:2,'==':3,'!=':3,'<':3,'<=':3,'>':3,'>=':3,'|':4,'^':5,'&':6,'<<':7,'>>':7,'+':8,'-':8,'*':9,'/':9,'//':9,'%':9};
const operators = Object.fromEntries(Object.entries(symbols).map(([a,b])=>[b,a]));
export const locations = new WeakMap();
const constantLocations = new WeakMap();
const detachedComment='#@detached ';
function readDetachedBlocks(source){
  const detached=[];
  if(!source.includes(detachedComment))return detached;
  for(const line of source.split('\n')){
    if(!line.startsWith(detachedComment))continue;
    try{
      const block=JSON.parse(line.slice(detachedComment.length));
      if(block?.type && typeof block.type==='string')detached.push(block);
    }catch{}
  }
  return detached;
}
function error(message,from,to){throw Object.assign(Error(message),{from,to});}

export const parseMatchPatterns=source=>parse(source,'patterns');
export const parseScript=source=>parse(source);
export const parseScriptValue=source=>parse(source,'value');

function parse(source,mode){
  const pattern = /[ \t\r]*(?:#[^\n]*|(\n|"(?:\\.|[^"\\\n])*"|`(?:\\.|[^`\\\n\r])*`|0[xX][0-9a-fA-F]+|0[bB][01]+|\d+(?:\.\d+)?(?:[eE][+-]?\d+)?|[A-Za-z_]\w*|<=|>=|==|!=|=>|<<|>>|\/\/|::|.))?/y;
  const tokens=[];
  while(pattern.lastIndex<source.length){
    const match=pattern.exec(source);
    if(!match[0])break;
    const token=match[1];
    if(token!==undefined)tokens.push({s:token,at:pattern.lastIndex-token.length});
  }
  const unquote=token=>token.slice(1,-1).replace(/\\([`\\])/g,'$1');
  const procedures=new Set();
  const legacyEntityCalls=[];
  for(const [index,token] of tokens.entries()){
    if(token.s==='proc'&&(!index||tokens[index-1].s==='\n')&&tokens[index+2]?.s==='('){
      const name=tokens[index+1].s;
      procedures.add(name.startsWith('`')?unquote(name):name);
    }
  }
  let i=0;
  const peek=()=>tokens[i]?.s;
  const fail=msg=>error(msg,tokens[i]?.at??source.length,(tokens[i]?.at??source.length)+(peek()?.length??0));
  const eat=s=>peek()===s && (++i,true);
  const need=s=>{if(!eat(s))fail('Expected '+s);};
  function id(allowQuoted=false,validate=scriptNameError){
    const token=peek();
    let name=token;
    if(token?.startsWith('`')){
      if(!allowQuoted)fail('Use letters, digits, or underscores here, starting with a letter or underscore');
      if(token.length===1)fail('Close the name with a backtick');
      if(!/^(?:\\[`\\]|[^`\\])*$/u.test(token.slice(1,-1)))fail('Use a backslash to escape a backtick or another backslash');
      name=unquote(token);
    }else if(!variableName(token)){
      if(token&&/^[A-Za-z_][A-Za-z_0-9]*$/.test(token))fail('Use at most 64 characters in a name');
      fail(allowQuoted?'Use letters, digits, or underscores starting with a letter or underscore, or enclose the name in backticks':
        'Use letters, digits, or underscores, starting with a letter or underscore');
    }
    const reason=validate(name);
    if(reason)fail(reason);
    i++;
    return name;
  }
  function qualified(allowQuoted=false){
    const name=id(allowQuoted);
    return eat('.')?name+'.'+id(allowQuoted):name;
  }
  function stringLiteral(){
    if(!peek()?.startsWith('"'))fail('Expected a quoted string');
    let value;
    try{value=JSON.parse(peek());}catch{fail('Invalid string');}
    i++;
    return value;
  }
  const eol=()=>{if(peek()!==undefined && !eat('\n'))fail('Start a new line');while(eat('\n')){}};
  const mark=(obj,start)=>{locations.set(obj,{from:start,to:tokens[i-1]?.at+tokens[i-1]?.s.length});return obj;};
  function args(){
    need('(');const values=[];
    if(!eat(')')){
      do{values.push(expr());}while(eat(','));need(')');
    }
    return values;
  }
  function numeric(sign=1){
    const token=tokens[i++].s;
    const result=sign*Number(token);
    if(!Number.isFinite(result))error('Use a finite number',tokens[i-1].at,tokens[i-1].at+token.length);
    return !/^0[xXbB]/.test(token)&&/[.eE]/.test(token)?{real:result}:result;
  }
  function expr(level=0){
    const start=tokens[i]?.at;let value;
    if(peek()===undefined||['\n',')',','].includes(peek()))fail('Expected a value');
    if(eat('(')){value=expr();need(')');}
    else if(eat('not'))value={calc:'not',left:expr(10)};
    else if(eat('~'))value={calc:'bit_not',left:expr(10)};
    else if(eat('-'))value=/^\d/.test(peek()??'')?numeric(-1):{calc:'negate',left:expr(10)};
    else if(/^\d/.test(peek()??''))value=numeric();
    else if(peek()?.startsWith('"'))value=stringLiteral();
    else if(eat('none'))value=null;
    else if(eat('true'))value=true;
    else if(eat('false'))value=false;
    else if(peek()==='R'&&tokens[i+1]?.s==='['){
      i+=2;
      const key=stringLiteral();
      if(!variableName(key))fail('Expected a resource key using letters, digits, or underscores');
      need(']');value={text:key};
    }
    else {
      const quoted=peek()?.startsWith('`'),name=qualified(true),[scope,key]=name.split('.');
      if(eat('::')){
        const variant=id();
        value={variant:[name,variant],args:peek()==='('?args():[]};
      }else if(peek()==='('){
        value={call:name==='controller_connected'&&!quoted?'entity.controller_connected':name,args:args()};
        if(scope==='entity'&&Object.hasOwn(entityQueryAliases,key))legacyEntityCalls.push([value,key]);
      }
      else if(key && scopes.includes(scope))value={scope,get:key};
      else if(key && scope==='const')value={constant:key};
      else if(name==='contact.entity')value={contact:true};
      else if(name==='each.entity')value={selectedEntity:true};
      else if(key && scope==='entity')value={actor:key};
      else if(key && scope==='R')value={text:key};
      else if(key && ['item','button','actor','action','pressed','released','text'].includes(scope))value={[scope]:key};
      else if(!key)value={param:name};
      else fail('Unknown name '+name);
    }
    while((precedence[peek()]??0)>level){
      const op=tokens[i++].s;
      value={calc:symbols[op],left:value,right:expr(precedence[op])};
    }
    return value!==null && typeof value==='object'?mark(value,start):value;
  }
  function matchPatterns(){
    if(eat('_'))return null;
    const patterns=[];
    do {
      const at=tokens[i]?.at??source.length;
      const pattern=expr(precedence['|']);
      if(!constantType(pattern)&&pattern?.constant==null&&!pattern?.variant)
        error('Use a literal or a const for a match pattern',at,tokens[i-1]?.at+tokens[i-1]?.s.length);
      patterns.push(pattern);
    }while(eat('|'));
    return patterns;
  }
  if(mode==='value'){
    const result=expr();
    if(peek()!==undefined)fail('Use one expression');
    return result;
  }
  if(mode==='patterns'){
    const patterns=matchPatterns();
    if(peek()!==undefined)fail('Separate match patterns with |');
    return patterns;
  }
  function matchBlock(){
    const subject=expr();need('{');eol();
    const arms=[];
    while(!eat('}')){
      if(arms.some(arm=>arm.patterns===null))fail('The wildcard arm must come last');
      const at=tokens[i]?.at??source.length;
      const patterns=matchPatterns();need('=>');need('{');
      while(eat('\n')){}
      const statements=body();need('}');eat(',');
      arms.push(mark({patterns,body:statements},at));
      if(peek()!=='}')eol();
    }
    if(!arms.length)fail('Add at least one match arm');
    return {op:'match',subject,arms};
  }
  function matchHeader(){
    if(peek()!=='match')return false;
    for(let next=i+1;next<tokens.length&&tokens[next].s!=='\n';next++){
      if(tokens[next].s==='{')return true;
    }
    return !['(','.'].includes(tokens[i+1]?.s);
  }
  let allowValueReturn=false;
  function body(){
    const rows=[];
    function branch(start){
      const condition=expr();eat('then');eol();
      return mark({op:'if',condition,body:body()},start);
    }
    while(peek()!==undefined && !['end','else','elif','}'].includes(peek())){
      const start=tokens[i].at;let row;
      if(peek()==='init_properties'&&tokens[i+1]?.s==='\n'){
        i++;eol();row={op:'init_properties',body:body()};need('end');
      }else if(peek()==='property'&&variableName(tokens[i+1]?.s)&&tokens[i+2]?.s==='='){
        i++;const name=id();need('=');row={op:'init_property',name,value:expr()};
      }else if(['apply_shaders','apply_background_shaders'].includes(peek())){
        const op=id();eol();
        const passes=[];
        while(!eat('end')){
          const at=tokens[i]?.at??source.length;
          need('shader');need('(');
          const shader=expr(),parameters=Object.create(null);
          if(typeof shader!=='string')fail('Choose a shader asset name');
          while(eat(',')){
            const name=peek()?.startsWith('"')?expr():id();
            if(typeof name!=='string'||Object.hasOwn(parameters,name))fail('Use each shader parameter once');
            need(':');
            if(eat('[')){
              const values=[expr()];
              while(eat(','))values.push(expr());
              need(']');parameters[name]=values;
            }else parameters[name]=[expr()];
          }
          need(')');eol();
          passes.push(mark({shader,parameters},at));
          if(passes.length>8)fail('Use up to eight passes in a pipeline');
        }
        row={op,passes};
      }else if(peek()==='let'&&tokens[i+2]?.s==='='){
        i++;const name=id();need('=');row={op:'let',name,value:expr()};
      }else if(matchHeader()){
        i++;row=matchBlock();
      }else if(eat('if')){
        row=branch(start);
        let tail=row;
        while(eat('elif')){
          const next=branch(tokens[i-1].at);
          tail.otherwise=[next];
          tail=next;
        }
        if(eat('else')){eol();tail.otherwise=body();}
        need('end');
      }else if(eat('while')){
        const condition=expr();eol();
        row={op:'while',condition,body:body()};
        need('end');
      }else if(peek()==='for'&&tokens[i+1]?.s==='each'&&tokens[i+2]?.s!=='from'){
        i+=2;
        if(eat('contact')){
          eol();row={op:'for_contact',body:body()};
        }else if(eat('player')){
          eol();row={op:'for_entity',by:'players',body:body()};
        }else{
          need('entity');
          const by=id(),values=args();
          if(!entityGroups.includes(by))fail('Choose of_type, with_tag, or clones_of');
          const [match,clones='all']=values;
          if(by==='clones_of'?values.length!==1:values.length!==2||!cloneScopes.includes(clones))
            fail(by==='clones_of'?'Supply the source entity ID':'Supply a type or tag and choose '+cloneScopes.join(', '));
          eol();row={op:'for_entity',by,match,clones,body:body()};
        }
        need('end');
      }else if(peek()==='for'&&tokens[i+1]?.s!=='('){
        i++;const name=id();need('from');const first=expr();need('to');const last=expr();
        const step=eat('step')?expr():1;
        eol();row={op:'for_range',name,first,last,step,body:body()};need('end');
      }else if(peek()==='repeat' && (tokens[i+1]?.s!=='(' || tokens[i+1].at>tokens[i].at+6)){
        i++;
        const times=expr();eol();row={op:'repeat',times,body:body()};need('end');
      }else if(controlTransfers.includes(peek())){
        const op=id();
        if(peek()==='('&&tokens[i+1]?.s===')'){i+=2;}
        if(allowValueReturn&&op==='return'&&peek()!==undefined&&!['\n','}'].includes(peek()))row={op,value:expr()};
        else {if(peek()!==undefined&&!['\n','}'].includes(peek()))fail('Use '+op+' without a value');row={op};}
      }else if(peek()==='change' && scopes.includes(tokens[i+1]?.s) && tokens[i+2]?.s==='.'){
        i++;
        const [scope,name]=qualified(true).split('.');
        need('by');row={op:'change',scope,name,value:expr()};
      }else {
        const quoted=peek()?.startsWith('`'),name=qualified(true);
        if(eat('=')){
          const [scope,key]=name.split('.');
          if(!key || !scopes.includes(scope))fail('Use a variable scope before the name');
          row={op:'set',scope,name:key,value:expr()};
        }else {
          const values=args();
          if(!quoted&&name==='wait'&&values.length===1)row={op:'wait',ticks:values[0]};
          else if(!quoted&&name==='wait_seconds'){
            if(values.length!==1)fail('wait_seconds takes one duration in seconds');
            row={op:name,seconds:values[0]};
          }
          else if((!quoted&&!procedures.has(name)&&Object.hasOwn(Blocks,name))||
            (name.startsWith('builtin.')&&Object.hasOwn(Blocks,name.slice(8)))){
            const op=name.startsWith('builtin.')?name.slice(8):name, fields=Blocks[op][1];
            if(values.length>fields.length || fields.slice(values.length).some(f=>f[3]!=='optional'))error(op+' takes '+fields.length+' arguments',start,tokens[i-1].at+1);
            row={op,...Object.fromEntries(fields.map(([key],j)=>[key,values[j]??null]))};
          }else row={op:'call',name,args:values};
        }
      }
      rows.push(mark(row,start));if(peek()!=='}')eol();
    }
    return rows;
  }
  const events=Object.create(null), routines=Object.create(null),constants=Object.create(null),imports=[],declarations=[];
  const game=Object.fromEntries(['globals','flags','events','controls','menus','resources'].map(kind=>[kind,Object.create(null)]));
  const collections={types:Object.create(null),inventories:Object.create(null),arrays:Object.create(null)};
  const types=Object.create(null);
  while(eat('\n')){}
  while(peek()!==undefined){
    const start=tokens[i].at;
    if(eat('use')){imports.push(id());eol();continue;}
    if(['enum','bitflags'].includes(peek())){
      const kind=tokens[i++].s,name=id(),members=Object.create(null);
      if(Object.hasOwn(types,name))fail('Use a unique type name');
      need('{');while(eat('\n')){}
      while(!eat('}')){
        const member=id(),fields=[];
        if(Object.hasOwn(members,member))fail('Use a unique member name');
        if(kind==='enum'&&eat('(')){
          do {fields.push(id());}while(eat(','));need(')');
        }
        members[member]=fields;
        if(!eat(',')&&peek()!=='}')fail('Separate members with a comma');
        while(eat('\n')){}
      }
      types[name]={kind,members};eol();continue;
    }
    if(eat('object')){
      const name=id(),fields=Object.create(null);
      if(Object.hasOwn(collections.types,name))fail('Object type already exists');
      eol();
      while(!eat('end')){
        const field=id();if(Object.hasOwn(fields,field))fail('Duplicate object property');
        need(':');const type=id();fields[field]={type,...(eat('=')?{default:expr()}:{})};eol();
      }
      collections.types[name]=fields;eol();continue;
    }
    if(['game_properties','player_properties'].includes(peek())){
      const root=tokens[i++].s==='game_properties'?'game':'players';
      if(collections[root])fail('Properties already have an object type');
      need(':');collections[root]=id();eol();continue;
    }
    if(['inventory','array'].includes(peek())){
      const kind=tokens[i++].s,name=id(),group=kind==='inventory'?collections.inventories:collections.arrays;
      if(Object.hasOwn(group,name))fail('Collection name already exists');
      need(':');
      if(kind==='inventory'){const types=[id()];while(eat(','))types.push(id());group[name]=types;}
      else group[name]=id();
      eol();continue;
    }
    if(['input','menu','menu_screen'].includes(peek())){
      const kind=tokens[i++].s,name=id(),group=kind==='input'?game.controls:game.menus;
      if(Object.hasOwn(group,name))fail('Use a unique '+kind+' name');
      need('=');
      const read=kind==='input'?id:expr;
      const entries=[read()];while(eat(','))entries.push(read());
      if(kind!=='input'&&(entries.length<2||entries.some(label=>typeof label!=='string')))
        fail('Give the menu a title and one or more text options');
      group[name]=kind==='input'?entries:{title:entries[0],options:entries.slice(1),...(kind==='menu_screen'?{fullScreen:true}:{})};
      eol();continue;
    }
    if(eat('resource')){
      const name=id();need('=');
      const text=expr();
      if(Object.hasOwn(game.resources,name)||!validResourceText(text))
        fail('Give each resource a unique name and a quoted string of up to 4096 bytes');
      game.resources[name]=text;eol();continue;
    }
    if(['global','flag','event'].includes(peek())){
      const kind=tokens[i++].s,name=id(kind!=='event');
      const values=game[{global:'globals',flag:'flags',event:'events'}[kind]];
      const literal=kind==='event'?(eat('=')?expr():name.replaceAll('_',' ')):(need('='),expr());
      if(Object.hasOwn(values,name)||!constantType(literal)||(kind==='flag'&&typeof literal!=='boolean')||
        (kind==='event'&&(typeof literal!=='string'||!literal.trim()||literal.length>100)))
        fail('Use a unique name and a valid '+kind+' value');
      values[name]=literal;eol();continue;
    }
    if(eat('const')){
      const name=id(true);need('=');
      const literal=expr();
      if(Object.hasOwn(constants,name)||!constantType(literal))fail('Give each constant a unique name and a literal value');
      constants[name]=literal;
      declarations.push([start,tokens[i-1].at+tokens[i-1].s.length]);
      eol();continue;
    }
    if(eat('on')){
      let name;
      if(['after','every'].includes(peek())&&/^\d/.test(tokens[i+1]?.s??'')){
        const mode=id(),seconds=Number(tokens[i++].s);
        need('seconds');name=mode+'.'+Math.round(seconds*60);
        if(!timerEvent(name))fail('Use a timer between one tick and six hours');
      }else if(eat('controller')){
        const edge=id(),player=peek();
        if(!/^[1-4]$/.test(player??''))fail('Choose player 1 to 4.');
        i++;name='controller_'+edge+'.'+player;
      }else if(eat('take')){
        need('damage');name='damage';
      }else name=eat('game')?(need('startup'),'game_startup'):eat('collide')?'begin_contact':eat('clone')?'clone_start':qualified();
      if(!Events.includes(name)&&!inputEvent(name)&&!receivedEvent(name)&&!timerEvent(name)&&!controllerEvent(name)||Object.hasOwn(events,name))error('Unknown or duplicate event '+name,start,tokens[i-1].at+name.length);
      eol();events[name]=body();
    }else if(eat('def') || eat('proc')){
      const kind=tokens[i-1].s,name=id(true,routineNameError),params=[];need('(');
      if(!eat(')')){
        do {
          const param=id(true);
          params.push([param,eat(':')?id():undefined]);
        } while(eat(','));
        need(')');
      }
      let signature;
      try{signature=parameterSignature(params);}catch(err){fail(err.message);}
      if(Object.hasOwn(routines,name))fail('Routine '+JSON.stringify(name)+' is already defined');
      const returnType=kind==='def'&&eat(':')?id():null;
      eol();let routine;
      if(returnType){allowValueReturn=true;routine={...signature,returnType,body:body()};allowValueReturn=false;}
      else if(kind==='def'){need('return');routine={...signature,result:expr()};eol();}
      else routine={...signature,body:body()};
      routines[name]=mark(routine,start);
    }else fail('Expected a declaration, routine, or event handler');
    need('end');eol();
  }
  const detached=readDetachedBlocks(source);
  if(!imports.includes('entity'))for(const [call,key] of legacyEntityCalls){
    const {name,args}=entityQueryFor(key,call.args);
    call.call='entity.'+name;call.args=args;
  }
  const script={events,routines,imports,...(declarations.length?{constants}:{}),...(Object.keys(types).length?{types}:{}),
    ...(Object.values(game).some(group=>Object.keys(group).length)?{declarations:game}:{}),
    ...(Object.values(collections).some(group=>Object.keys(group).length)?{collections}:{}),...(detached.length?{detached}:{})};
  constantLocations.set(script,declarations);
  return script;
}

const formatCall=name=>name.includes('.')?name.split('.').map(part=>formatName(part)).join('.'):formatName(name,true);
function value(v){
  if(v===null)return 'none';
  if(typeof v!=='object')return JSON.stringify(v);
  if(v.real!==undefined) {
    const text=String(v.real);
    return /[.eE]/.test(text)?text:text+'.0';
  }
  if(v.variant)return v.variant.join('::')+(v.args.length?'('+v.args.map(value).join(', ')+')':'');
  if(v.call)return formatCall(v.call)+'('+v.args.map(value).join(', ')+')';
  if(v.param)return formatName(v.param,true);
  if(v.contact===true)return 'contact.entity';
  if(v.selectedEntity===true)return 'each.entity';
  if(v.constant!=null)return 'const.'+formatName(v.constant);
  if(v.get!=null)return v.scope+'.'+formatName(v.get);
  if(v.text!==undefined)return variableName(v.text)?'R.'+v.text:'R['+JSON.stringify(v.text)+']';
  if(v.actor)return "entity."+v.actor;
  if(v.pressed)return 'pressed.'+v.pressed;
  if(v.released)return 'released.'+v.released;
  if(v.action)return 'action.'+v.action;
  if(v.button || v.item)return v.button?'button.'+v.button:'item.'+v.item;
  if(v.calc==='not')return '(not '+value(v.left)+')';
  if(v.calc==='bit_not')return '~('+value(v.left)+')';
  if(v.calc==='negate')return '-('+value(v.left)+')';
  if(unaryMath.includes(v.calc))return 'math.'+v.calc+'('+value(v.left)+')';
  if(binaryMath.includes(v.calc))return 'math.'+v.calc+'('+value(v.left)+', '+value(v.right)+')';
  return '('+value(v.left)+' '+operators[v.calc]+' '+value(v.right)+')';
}
export const formatScriptValue=value;
export const formatMatchPatterns=patterns=>patterns===null?'_':patterns.map(value).join(' | ');
const constantLines=constants=>Object.entries(constants??{}).map(([name,literal])=>'const '+formatName(name)+' = '+value(literal));
export function replaceScriptConstants(source,script,constants){
  const ranges=constantLocations.get(script)??[];
  for(const [from,to] of [...ranges].reverse()){
    const start=source.lastIndexOf('\n',from-1)+1;
    const end=source.indexOf('\n',to);
    if(!source.slice(to,end===-1?undefined:end).trim())
      source=source.slice(0,start)+source.slice(end===-1?source.length:end+1);
    else source=source.slice(0,from)+source.slice(to);
  }
  const lines=constantLines(constants);
  if(!lines.length)return source;
  const separator=source&&!source.startsWith('\n')?'\n\n':'\n';
  return lines.join('\n')+separator+source;
}
export function formatScript(script){
  const lines=[];
  function body(rows,n){
    const pad='  '.repeat(n);
    for(const b of rows){
      if(b.op==='init_properties'){
        lines.push(pad+'init_properties');body(b.body,n+1);lines.push(pad+'end');continue;
      }
      if(b.op==='init_property'){
        lines.push(pad+'property '+b.name+' = '+value(b.value));continue;
      }
      if(b.op==='apply_shaders'||b.op==='apply_background_shaders'){
        lines.push(pad+b.op);
        for(const pass of b.passes){
          const args=[JSON.stringify(pass.shader),...Object.entries(pass.parameters??{}).map(([key,values])=>
            (variableName(key)?key:JSON.stringify(key))+': '+(values.length===1?value(values[0]):'['+values.map(value).join(', ')+']'))];
          lines.push(pad+'  shader('+args.join(', ')+')');
        }
        lines.push(pad+'end');continue;
      }
      if(b.op==='if'){
        const {branches,otherwise}=conditionalBranches(b);
        for(const [index,branch] of branches.entries()){
          lines.push(pad+(index?'elif':'if')+' '+value(branch.condition)+' then');
          body(branch.body,n+1);
        }
        if(otherwise){lines.push(pad+'else');body(otherwise,n+1);}
        lines.push(pad+'end');continue;
      }
      if(b.op==='match'){
        lines.push(pad+'match '+value(b.subject)+' {');
        for(const arm of b.arms){
          lines.push(pad+'  '+formatMatchPatterns(arm.patterns)+' => {');
          body(arm.body,n+2);
          lines.push(pad+'  },');
        }
        lines.push(pad+'}');continue;
      }
      if(b.op==='while'||b.op==='repeat'){
        lines.push(pad+b.op+' '+value(b.op==='repeat'?b.times:b.condition));body(b.body,n+1);
        lines.push(pad+'end');continue;
      }
      if(b.op==='for_range'){
        lines.push(pad+'for '+b.name+' from '+value(b.first)+' to '+value(b.last)+
          (b.step===undefined||b.step===1?'':' step '+value(b.step)));
        body(b.body,n+1);lines.push(pad+'end');continue;
      }
      if(b.op==='for_contact'){
        lines.push(pad+'for each contact');body(b.body,n+1);
        lines.push(pad+'end');continue;
      }
      if(b.op==='for_entity'){
        const args=b.by==='clones_of'?[b.match]:[b.match,b.clones??'all'];
        lines.push(pad+(b.by==='players'?'for each player':'for each entity '+b.by+'('+args.map(value).join(', ')+')'));body(b.body,n+1);
        lines.push(pad+'end');continue;
      }
      let line;
      if(b.op==='let')line='let '+b.name+' = '+value(b.value);
      else if(b.op==='set')line=b.scope+'.'+formatName(b.name)+' = '+value(b.value);
      else if(b.op==='change')line='change '+b.scope+'.'+formatName(b.name)+' by '+value(b.value);
      else if(b.op==='wait')line='wait('+value(b.ticks)+')';
      else if(b.op==='wait_seconds')line='wait_seconds('+value(b.seconds)+')';
      else if(controlTransfers.includes(b.op))line=b.op+(b.op==='return'&&Object.hasOwn(b,'value')?' '+value(b.value):'');
      else if(b.op==='call')line=formatCall(b.name)+'('+b.args.map(value).join(', ')+')';
      else {
        const inputs=Blocks[b.op][1].filter(([key])=>
          (key!=='playback'||!roomTrackCommands.includes(b.op)||b.playback==='restart')
          && (b.op!=='set_room_exit'||key!=='seamless'||(b.seamless??true)!==true));
        line=(script.routines?.[b.op]?.body?'builtin.':'')+b.op+'('+inputs.map(([key,,fallback,optional])=>value(Object.hasOwn(b,key)?b[key]:optional?null:fallback)).join(', ')+')';
      }
      lines.push(pad+line);
    }
  }
  for(const name of script.imports??[])lines.push('use '+name);
  for(const [name,definition] of Object.entries(script.types??{})){
    lines.push(definition.kind+' '+name+' {');
    for(const [member,fields] of Object.entries(definition.members))lines.push('  '+member+(fields.length?'('+fields.join(', ')+')':'')+',');
    lines.push('}','');
  }
  for(const [kind,collection] of [['global','globals'],['flag','flags'],['event','events']]){
    for(const [name,literal] of Object.entries(script.declarations?.[collection]??{}))lines.push(kind+' '+formatName(name)+' = '+value(literal));
  }
  for(const [name,literal] of Object.entries(script.declarations?.resources??{}))lines.push('resource '+name+' = '+value(literal));
  for(const [name,keys] of Object.entries(script.declarations?.controls??{}))lines.push('input '+name+' = '+keys.join(', '));
  for(const [name,menu] of Object.entries(script.declarations?.menus??{}))
    lines.push((menu.fullScreen?'menu_screen ':'menu ')+name+' = '+[menu.title,...menu.options].map(value).join(', '));
  for(const [name,fields] of Object.entries(script.collections?.types??{})){
    lines.push('object '+name);
    for(const [field,config] of Object.entries(fields))lines.push('  '+field+': '+config.type+(Object.hasOwn(config,'default')?' = '+value(config.default):''));
    lines.push('end','');
  }
  for(const [name,types] of Object.entries(script.collections?.inventories??{}))lines.push('inventory '+name+': '+types.join(', '));
  for(const [name,type] of Object.entries(script.collections?.arrays??{}))lines.push('array '+name+': '+type);
  if(script.collections?.game)lines.push('game_properties: '+script.collections.game);
  if(script.collections?.players)lines.push('player_properties: '+script.collections.players);
  const constants=constantLines(script.constants);
  if(constants.length)lines.push(...constants,'');
  for(const [name,r] of Object.entries(script.routines??{})){
    lines.push((r.body&&!r.returnType?'proc ':'def ')+formatName(name,true)+'('+formatParameters(r,name=>formatName(name,true))+')'+(r.returnType?': '+r.returnType:''));
    if(r.body)body(r.body,1);else lines.push('  return '+value(r.result));
    lines.push('end','');
  }
  for(const [name,rows] of Object.entries(script.events??{})){
    const [kind,ticks]=name.split('.');
    const label=name==='game_startup'?'game startup':name==='clone_start'?'clone':name==='damage'?'take damage':controllerEvent(name)?kind.replace('_',' ')+' '+ticks:
      timerEvent(name)?kind+' '+Number((Number(ticks)/60).toFixed(6))+' seconds':name;
    lines.push('on '+label);body(rows,1);lines.push('end','');
  }
  for(const block of script.detached??[])lines.push(detachedComment+JSON.stringify(block));
  return lines.join('\n');
}
