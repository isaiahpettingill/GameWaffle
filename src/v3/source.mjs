// Restricted AssemblyScript text surface over the existing Blockly AST.
// Class declarations are only emitted/accepted for an existing module file.
import ts from 'typescript';
import {normalizeV3Routines,validateV3Routines} from './routines.mjs';
import {commands,identifier,queries,scalar,scopeType,receiverParams,isInstanceMethod} from './api.mjs';
const q=JSON.stringify;
const typeFrom=Object.fromEntries(Object.entries(scalar).map(([a,b])=>[b,a]));
const symbol={add:'+',subtract:'-',multiply:'*',divide:'/',remainder:'%',equal:'==',not_equal:'!=',less:'<',less_equal:'<=',greater:'>',greater_equal:'>=',and:'&&',or:'||',bit_and:'&',bit_or:'|',bit_xor:'^',shift_left:'<<',shift_right:'>>'};
const operation=Object.fromEntries(Object.entries(symbol).map(([a,b])=>[b,a]));
const scopes=['local','local_real','local_bool','local_string','global','global_real','global_bool','global_string','flag','static','static_real','static_bool','static_string'];
const eventName=event=>'on_'+event.replaceAll('_','_u_').replaceAll('.','_d_');
const decodeEvent=name=>name.slice(3).replaceAll('_d_','.').replaceAll('_u_','_');
const nameCheck=name=>{if(!identifier(name))throw Error('Use an AssemblyScript identifier: '+name);return name;};
const qualified=name=>name.split('.').map(nameCheck).join('.');
const queryName=name=>'query_'+name.replaceAll('.','__');
const queryByName=Object.fromEntries(Object.keys(queries).map(name=>[queryName(name),name]));
export const v3Locations=new WeakMap();
const methodTypes=['integer','real','boolean','string'];
export function formatV3(unit,moduleName=''){
  unit=normalizeV3Routines(unit);
  let instance=false;
  const self={param:receiverParams[1]};
  const isSelf=v=>instance&&v?.param===self.param;
  const expression=v=>{
    if(v===null)return 'null';
    if(typeof v!=='object')return q(v);
    if(v.real!==undefined)return 'f64('+v.real+')';
    if(v.get!=null)return 'gw.get_'+v.scope+'('+q(v.get)+')';
    if(v.param)return nameCheck(v.param);
    if(v.variant)return 'gw.variant('+[...v.variant.map(q),...v.args.map(expression)].join(', ')+')';
    if(v.contact===true)return 'gw.contact_entity()';
    if(v.selectedEntity===true)return 'gw.selected_entity()';
    if(v.item!=null)return 'gw.item('+q(v.item)+')';
    if(v.constant!=null)return nameCheck(v.constant);
    if(v.actor)return 'gw.actor_'+nameCheck(v.actor)+'()';
    for(const k of ['button','action','pressed','released','text'])if(v[k]!=null)return 'gw.'+k+'('+q(v[k])+')';
    if(v.call==='inventory.get'&&instance&&v.args[0]===moduleName&&isSelf(v.args[1]))return 'this.'+v.args[2];
    if(v.call&&instance&&v.args[0]?.param===receiverParams[0]&&isSelf(v.args[1])&&isInstanceMethod(unit.routines?.[v.call]))return 'this.'+nameCheck(v.call)+'('+v.args.slice(2).map(expression).join(', ')+')';
    if(v.call)return (Object.hasOwn(queries,v.call)?'gw.'+queryName(v.call):qualified(v.call))+'('+v.args.map(expression).join(', ')+')';
    if(v.calc==='not'||v.calc==='bit_not'||v.calc==='negate')return '('+({not:'!',bit_not:'~',negate:'-'}[v.calc])+expression(v.left)+')';
    if(symbol[v.calc])return '('+expression(v.left)+' '+symbol[v.calc]+' '+expression(v.right)+')';
    if(v.calc==='integer_divide')return 'gw.integer_divide('+expression(v.left)+', '+expression(v.right)+')';
    if(['abs','to_real','to_integer','floor','ceil','round','trunc','sqrt','sin','cos','tan','asin','acos','atan','log','exp','copy'].includes(v.calc))return 'gw.'+v.calc+'('+expression(v.left)+')';
    if(['min','max','pow','atan2'].includes(v.calc))return 'gw.'+v.calc+'('+expression(v.left)+', '+expression(v.right)+')';
    throw Error('This block is not yet available in V3 text: '+q(v));
  };
  let count=0;
  const body=(rows,level)=>rows.map(b=>{
    const pad='  '.repeat(level),e=expression;
    const block=rows=>'{\n'+body(rows,level+1)+pad+'}';
    let line;
    switch(b.op){
      case 'init_properties': return '';
      case 'set': line='gw.set_'+b.scope+'('+q(b.name)+', '+e(b.value)+');';break;
      case 'change': line='gw.change_'+b.scope+'('+q(b.name)+', '+e(b.value)+');';break;
      case 'if': line='if ('+e(b.condition)+') '+block(b.body)+(b.otherwise?' else '+block(b.otherwise):'');break;
      case 'let':line='let '+nameCheck(b.name)+' = '+e(b.value)+';';break;
      case 'for_contact':line='for (const contact of gw.contacts()) '+block(b.body);break;
      case 'for_entity':line='for (const entity of gw.entities('+[q(b.by),...(b.by==='players'?[]:[e(b.match),q(b.clones??'all')])].join(', ')+')) '+block(b.body);break;
      case 'for_range':line='for (const '+nameCheck(b.name)+' of gw.range('+[b.first??1,b.last??10,b.step??1].map(e).join(', ')+')) '+block(b.body);break;
      case 'match':{
        const arms=b.arms.map(arm=>{
          const patterns=arm.patterns===null?[null]:arm.patterns;
          return patterns.map(pattern=>pad+'  '+(pattern===null?'default:':'case '+(pattern.variant?'gw.variant('+[...pattern.variant.map(q),...pattern.args.map(arg=>'gw.bind('+q(arg.param)+')')].join(', ')+')':e(pattern))+':')).join('\n')+' {\n'+body(arm.body,level+2)+pad+'    break;\n'+pad+'  }';
        });
        line='switch ('+e(b.subject)+') {\n'+arms.join('\n')+'\n'+pad+'}';break;
      }
      case 'while': line='while ('+e(b.condition)+') '+block(b.body);break;
      case 'repeat': {const id='repeat_'+count++;line='for (let '+id+': i64 = '+e(b.times)+'; '+id+' > 0; '+id+'--) '+block(b.body);break;}
      case 'apply_shaders':case 'apply_background_shaders':line='gw.'+b.op+'('+b.passes.map(pass=>'gw.shader('+[q(pass.shader),...Object.entries(pass.parameters??{}).map(([name,values])=>'gw.parameter('+[q(name),...values.map(e)].join(', ')+')')].join(', ')+')').join(', ')+');';break;
      case 'wait':line='gw.wait('+e(b.ticks)+');';break;
      case 'wait_seconds':line='gw.wait_seconds('+e(b.seconds)+');';break;
      case 'return':line='return'+(Object.hasOwn(b,'value')?' '+e(b.value):'')+';';break;
      case 'break':case 'continue':line=b.op+';';break;
      case 'call':line=instance&&b.args[0]?.param===receiverParams[0]&&isSelf(b.args[1])&&isInstanceMethod(unit.routines?.[b.name])?'this.'+nameCheck(b.name)+'('+b.args.slice(2).map(e).join(', ')+');':qualified(b.name)+'('+b.args.map(e).join(', ')+');';break;
      case 'inventory_set':if(instance&&b.inventory===moduleName&&isSelf(b.index)){line='this.'+b.property+' = '+e(b.value)+';';break;}
        // Other inventory writes use the regular API.
        line='gw.inventory_set('+commands.inventory_set.map(f=>e(b[f.key]??f.defaultValue)).join(', ')+');';break;
      default:{
        const spec=commands[b.op];if(!spec)throw Error('This block is not yet available in V3 text: '+b.op);
        line='gw.'+b.op+'('+spec.map(f=>e(Object.hasOwn(b,f.key)?b[f.key]:f.defaultValue)).join(', ')+');';
      }
    }
    return pad+line+'\n';
  }).join('');
  const lines=['import * as gw from "gamewaffle";'];
  for(const name of unit.imports??[])lines.push('import { '+nameCheck(name)+' } from "./'+name+'";');
  for(const [name,value] of Object.entries(unit.constants??{}))lines.push('const '+nameCheck(name)+' = '+expression(value)+';');
  if(moduleName){
    lines.push('export class '+nameCheck(moduleName)+' {');
    for(const [name,field] of Object.entries(unit.collections?.types?.[moduleName]??{}))
      lines.push('  '+nameCheck(name)+': '+(scalar[field.type]??nameCheck(field.type))+(Object.hasOwn(field,'default')?' = '+expression(field.default):'')+';');
  }
  for(const [name,r] of Object.entries(unit.routines??{})){
    instance=Boolean(moduleName&&isInstanceMethod(r));
    const args=r.params.map((p,i)=>nameCheck(p)+': '+scalar[r.paramTypes?.[i]??'integer']).slice(instance?2:0).join(', ');
    if(r.body){
      const lead=moduleName?(instance?'  ':'  static '):'function ';
      lines.push(lead+nameCheck(name)+'('+args+'): void {\n'+body(r.body,moduleName?2:1)+'  '.repeat(moduleName?1:0)+'}');
    }else{
      const lead=moduleName?(instance?'  ':'  static '):'const ';
      lines.push(lead+nameCheck(name)+' = ('+args+')'+(r.returnType?': '+scalar[r.returnType]:'')+' => '+expression(r.result)+';');
    }
  }
  instance=false;
  if(moduleName)lines.push('}');
  else for(const [event,rows] of Object.entries(unit.events??{}))lines.push('export function '+eventName(event)+'(): void {\n'+body(rows,1)+'}');
  return lines.join('\n\n')+'\n';
}
export function scriptConfig(unit,moduleName=''){
  const config={};
  for(const key of ['declarations','types','detached'])if(unit[key]!=null)config[key]=unit[key];
  if(!moduleName&&unit.collections!=null)config.collections=unit.collections;
  const initial=Object.fromEntries(Object.entries(unit.events??{}).map(([event,rows])=>[event,rows.filter(b=>b.op==='init_properties')]).filter(([,rows])=>rows.length));
  if(Object.keys(initial).length)config.initial=initial;
  return config;
}
export function parseV3(source,{moduleName='',original={},metadata}={}){
  if(typeof source!=='string'||source.length>256_000)throw Error('V3 script is too large');
  const file=ts.createSourceFile('script.ts',source,ts.ScriptTarget.Latest,true,ts.ScriptKind.TS);
  if(file.parseDiagnostics.length){const d=file.parseDiagnostics[0];throw Object.assign(Error(ts.flattenDiagnosticMessageText(d.messageText,'\n')),{from:d.start,to:d.start+d.length});}
  const fail=(node,message)=>{throw Object.assign(Error(message),{from:node.getStart(file),to:node.end});};
  const unit={events:{},routines:{},constants:{},imports:[]};
  const match=/^\s*\/\/ @gw-config (.*)$/m.exec(source);
  let config;
  if(metadata!==undefined){config=metadata; if(!config||typeof config!=='object'||Array.isArray(config))fail(file,'Invalid GameWaffle configuration');}
  else if(match){try{config=JSON.parse(match[1]);}catch{fail(file,'Invalid GameWaffle configuration');}
    if(!config||typeof config!=='object'||Array.isArray(config))fail(file,'Invalid GameWaffle configuration');
  }else config=scriptConfig(original,moduleName);
  for(const key of ['declarations','types','collections','detached'])if(config[key]!=null)unit[key]=config[key];

  let params=new Set(),instance=false;
  const self=()=>({param:receiverParams[1]});
  const inventory=()=>({param:receiverParams[0]});
  const selfPath=node=>{
    const parts=[];while(ts.isPropertyAccessExpression(node)){parts.unshift(node.name.text);node=node.expression;}
    return node.kind===ts.SyntaxKind.ThisKeyword&&parts.length?parts.join('.') : null;
  };
  const callee=node=>{
    if(ts.isIdentifier(node))return node.text;
    if(instance&&ts.isPropertyAccessExpression(node)&&node.expression.kind===ts.SyntaxKind.ThisKeyword)return 'this.'+node.name.text;
    if(ts.isPropertyAccessExpression(node)&&ts.isIdentifier(node.expression))return node.expression.text+'.'+node.name.text;
    return fail(node,'Use a named GameWaffle or module function');
  };
  const string=node=>ts.isStringLiteral(node)?node.text:fail(node,'Use a literal name');
  const args=node=>node.arguments.map(expression);
  function expression(node){
    if(ts.isParenthesizedExpression(node))return expression(node.expression);
    if(ts.isNumericLiteral(node)){const n=Number(node.text);if(!Number.isSafeInteger(n))return fail(node,'Use f64(...) for real literals');return n;}
    if(ts.isStringLiteral(node))return node.text;
    if(node.kind===ts.SyntaxKind.TrueKeyword||node.kind===ts.SyntaxKind.FalseKeyword)return node.kind===ts.SyntaxKind.TrueKeyword;
    if(node.kind===ts.SyntaxKind.NullKeyword)return null;
    if(instance&&selfPath(node))return {call:'inventory.get',args:[moduleName,self(),selfPath(node)]};
    if(ts.isIdentifier(node))return params.has(node.text)?{param:node.text}:{constant:node.text};
    if(ts.isPrefixUnaryExpression(node)){
      const op={ [ts.SyntaxKind.ExclamationToken]:'not',[ts.SyntaxKind.MinusToken]:'negate',[ts.SyntaxKind.TildeToken]:'bit_not'}[node.operator];
      if(!op)return fail(node,'Unsupported unary operator');
      const left=expression(node.operand);return op==='negate'&&typeof left==='number'?-left:{calc:op,left};
    }
    if(ts.isBinaryExpression(node)){
      const calc=operation[node.operatorToken.getText(file)];if(!calc)return fail(node,'Unsupported expression operator');
      return {calc,left:expression(node.left),right:expression(node.right)};
    }
    if(ts.isCallExpression(node)){
      const name=callee(node.expression);
      if(name==='f64'&&node.arguments.length===1){const argument=node.arguments[0],raw=argument.getText(file);if(/^-?\d+(?:\.\d+)?(?:e[+-]?\d+)?$/i.test(raw)&&Number.isFinite(Number(raw)))return {real:Number(raw)};}
      const a=args(node);
      if(name.startsWith('this.'))return {call:name.slice(5),args:[inventory(),self(),...a]};
      if(name.startsWith('gw.')){
        const key=name.slice(3);
        if(key.startsWith('get_')&&scopes.includes(key.slice(4))&&a.length===1)return {scope:key.slice(4),get:string(node.arguments[0])};
        if(key.startsWith('actor_')&&queries['actor.'+key.slice(6)]&&!a.length)return {actor:key.slice(6)};
        if(['button','action','pressed','released','text'].includes(key)&&a.length===1)return {[key]:string(node.arguments[0])};
        if(key==='variant'&&a.length>=2)return {variant:[string(node.arguments[0]),string(node.arguments[1])],args:a.slice(2)};
        if(key==='bind'&&a.length===1)return {param:string(node.arguments[0])};
        if(key==='contact_entity'&&!a.length)return {contact:true};
        if(key==='selected_entity'&&!a.length)return {selectedEntity:true};
        if(key==='item'&&a.length===1)return {item:string(node.arguments[0])};
        if(queryByName[key])return {call:queryByName[key],args:a};
        if(['integer_divide','min','max','pow','atan2'].includes(key)&&a.length===2)return {calc:key,left:a[0],right:a[1]};
        if(['abs','to_real','to_integer','floor','ceil','round','trunc','sqrt','sin','cos','tan','asin','acos','atan','log','exp','copy'].includes(key)&&a.length===1)return {calc:key,left:a[0]};
        return fail(node,'Unknown value API '+name);
      }
      return {call:name,args:a};
    }
    return fail(node,'Use literals, state fields, operators, or named functions');
  }
  const scoped=(nodes,extra=[])=>{
    const outer=params;params=new Set([...outer,...extra]);
    try{return Array.from(nodes,statement);}finally{params=outer;}
  };
  const body=node=>scoped(ts.isBlock(node)?node.statements:[node]);
  function statement(node){
    const block=statementInner(node);
    v3Locations.set(block,{from:node.getStart(file),to:node.end});return block;
  }
  function statementInner(node){
    if(ts.isIfStatement(node))return {op:'if',condition:expression(node.expression),body:body(node.thenStatement),...(node.elseStatement?{otherwise:body(node.elseStatement)}:{})};
    if(ts.isWhileStatement(node))return {op:'while',condition:expression(node.expression),body:body(node.statement)};
    if(ts.isVariableStatement(node)){
      const list=node.declarationList,d=list.declarations[0];
      if(!(list.flags&ts.NodeFlags.Let)||list.declarations.length!==1||!ts.isIdentifier(d.name)||!d.initializer||d.type)fail(node,'Use an inferred let binding');
      const value=expression(d.initializer);params.add(d.name.text);
      return {op:'let',name:d.name.text,value};
    }
    if(ts.isForOfStatement(node)){
      const d=node.initializer?.declarations?.[0],call=node.expression;
      if(!d||node.initializer.declarations.length!==1||!ts.isIdentifier(d.name)||!ts.isCallExpression(call))fail(node,'Use a GameWaffle iterator');
      const iterator=callee(call.expression);
      if(iterator==='gw.contacts'&&!call.arguments.length)return {op:'for_contact',body:body(node.statement)};
      if(iterator==='gw.entities'&&[1,3].includes(call.arguments.length)){
        const by=string(call.arguments[0]);
        return {op:'for_entity',by,...(by==='players'?{}:{match:expression(call.arguments[1]),clones:string(call.arguments[2])}),body:body(node.statement)};
      }
      if(iterator!=='gw.range'||call.arguments.length!==3)fail(node,'Use for (const name of gw.range(first, last, step))');
      const [first,last,step]=args(call);
      return {op:'for_range',name:d.name.text,first,last,step,body:scoped(ts.isBlock(node.statement)?node.statement.statements:[node.statement],[d.name.text])};
    }
    if(ts.isSwitchStatement(node)){
      const arms=[];let patterns=[];
      for(const clause of node.caseBlock.clauses){
        if(ts.isDefaultClause(clause)){
          if(patterns.length)fail(clause,'Place wildcard after the last match arm');
          patterns=null;
        }else patterns.push(expression(clause.expression));
        if(!clause.statements.length)continue;
        const wrapper=clause.statements[0];
        if(clause.statements.length!==1||!ts.isBlock(wrapper)||!ts.isBreakStatement(wrapper.statements.at(-1)))fail(clause,'Use a braced match arm ending in break');
        const names=(patterns??[]).flatMap(p=>p?.variant?p.args.map(a=>a.param).filter(n=>n!=='_'):[]);
        arms.push({patterns,body:scoped(wrapper.statements.slice(0,-1),names)});
        patterns=[];
      }
      if(patterns?.length||!arms.length)fail(node,'Incomplete match arm');
      return {op:'match',subject:expression(node.expression),arms};
    }
    if(ts.isForStatement(node)){
      const d=node.initializer?.declarations?.[0],c=node.condition,i=node.incrementor;
      if(!d||node.initializer.declarations.length!==1||!ts.isIdentifier(d.name)||!d.initializer||!c||!ts.isBinaryExpression(c)||c.left.getText(file)!==d.name.text||c.operatorToken.kind!==ts.SyntaxKind.GreaterThanToken||c.right.getText(file)!=='0'||!i||!ts.isPostfixUnaryExpression(i)||i.operator!==ts.SyntaxKind.MinusMinusToken||i.operand.getText(file)!==d.name.text)return fail(node,'Use the Blockly repeat loop form');
      return {op:'repeat',times:expression(d.initializer),body:body(node.statement)};
    }
    if(ts.isReturnStatement(node))return {op:'return',...(node.expression?{value:expression(node.expression)}:{})};
    if(ts.isBreakStatement(node)&&!node.label)return {op:'break'};
    if(ts.isContinueStatement(node)&&!node.label)return {op:'continue'};
    if(instance&&ts.isExpressionStatement(node)&&ts.isBinaryExpression(node.expression)){
      const {left,right,operatorToken}=node.expression,path=selfPath(left);
      if(path){
        const op=operatorToken.getText(file),v=expression(right);
        const calc=operation[op.slice(0,-1)];
        if(op!=='='&&!calc)fail(node,'Use assignment or a compound arithmetic assignment');
        return {op:'inventory_set',inventory:moduleName,index:self(),property:path,value:op==='='?v:{calc,left:{call:'inventory.get',args:[moduleName,self(),path]},right:v}};
      }
    }
    if(ts.isExpressionStatement(node)&&ts.isCallExpression(node.expression)){
      const call=node.expression,name=callee(call.expression);
      if(['gw.apply_shaders','gw.apply_background_shaders'].includes(name)){
        const passes=call.arguments.map(pass=>{
          if(!ts.isCallExpression(pass)||callee(pass.expression)!=='gw.shader'||!pass.arguments.length)fail(pass,'Use a shader pass');
          const parameters=Object.fromEntries(pass.arguments.slice(1).map(param=>{
            if(!ts.isCallExpression(param)||callee(param.expression)!=='gw.parameter'||param.arguments.length<2)fail(param,'Use a shader parameter');
            return [string(param.arguments[0]),param.arguments.slice(1).map(expression)];
          }));
          return {shader:string(pass.arguments[0]),parameters};
        });
        return {op:name.slice(3),passes};
      }
      const a=args(call);
      if(name.startsWith('this.'))return {op:'call',name:name.slice(5),args:[inventory(),self(),...a]};
      if(!name.startsWith('gw.'))return {op:'call',name,args:a};
      const key=name.slice(3);
      for(const op of ['set','change'])if(key.startsWith(op+'_')&&scopes.includes(key.slice(op.length+1))&&a.length===2)return {op,scope:key.slice(op.length+1),name:string(call.arguments[0]),value:a[1]};
      if(key==='wait'&&a.length===1)return {op:key,ticks:a[0]};
      if(key==='wait_seconds'&&a.length===1)return {op:key,seconds:a[0]};
      const spec=commands[key];
      if(spec&&a.length===spec.length)return {op:key,...Object.fromEntries(spec.map((f,i)=>[f.key,a[i]]))};
      return fail(node,'Unknown command or incorrect arguments: '+name);
    }
    return fail(node,'Use Blockly-compatible instructions; persistent values belong to the state API');
  }
  function routine(node,name,isInstance=false,arrow=false){
    instance=isInstance;
    if(!node.body||(!arrow&&!node.type)||node.typeParameters?.length)fail(node,'Specify a scalar or void return type');
    const names=node.parameters.map(p=>{if(!ts.isIdentifier(p.name)||!methodTypes.includes(typeFrom[p.type?.getText(file)])||p.initializer||p.dotDotDotToken)fail(p,'Use a named scalar parameter');return p.name.text;});
    if(new Set(names).size!==names.length)fail(node,'Duplicate parameter');
    const paramTypes=node.parameters.map(p=>typeFrom[p.type.getText(file)]);
    if(instance){if(names.some(n=>receiverParams.includes(n)))fail(node,'Receiver arguments are reserved');names.unshift(...receiverParams);paramTypes.unshift('string','integer');}
    params=new Set(names);
    const resultType=node.type?.getText(file);
    if(arrow){
      if(ts.isBlock(node.body)||resultType&&!typeFrom[resultType])fail(node,'Value functions must be single-expression arrows');
      unit.routines[name]={params:names,paramTypes,...(resultType?{returnType:typeFrom[resultType]}:{}),result:expression(node.body)};
    }else if(resultType==='void')unit.routines[name]={params:names,paramTypes,body:body(node.body)};
    else fail(node,'Use a single-expression arrow for a value function');
    params=new Set();instance=false;
  }
  let foundClass=false;
  for(const node of file.statements){
    if(ts.isImportDeclaration(node)){
      const path=string(node.moduleSpecifier);
      if(path==='gamewaffle')continue;
      if(!path.startsWith('./')||!identifier(path.slice(2)))fail(node,'Import a Studio module');
      unit.imports.push(path.slice(2));continue;
    }
    if(ts.isClassDeclaration(node)){
      if(!moduleName||foundClass||node.name?.text!==moduleName||node.heritageClauses?.length||node.typeParameters?.length)fail(node,'Create a module in Studio before defining its single class');
      foundClass=true;
      const fields=Object.create(null);
      for(const m of node.members){
        if(ts.isPropertyDeclaration(m)){
          if(m.initializer&&ts.isArrowFunction(m.initializer)){
            if(!ts.isIdentifier(m.name)||m.type||m.modifiers?.some(m=>m.kind!==ts.SyntaxKind.StaticKeyword)||Object.hasOwn(unit.routines,m.name.text))fail(m,'Use a unique named arrow function');
            routine(m.initializer,m.name.text,!m.modifiers?.some(m=>m.kind===ts.SyntaxKind.StaticKeyword),true);continue;
          }
          if(!ts.isIdentifier(m.name)||!m.type||m.modifiers?.length||m.questionToken||m.exclamationToken)fail(m,'Use a named instance field with a declared scalar or module type');
          const raw=m.type.getText(file),type=typeFrom[raw]??raw;
          if(!identifier(type)||Object.hasOwn(fields,m.name.text))fail(m,'Invalid or duplicate instance field');
          const field={type};
          if(m.initializer){
            const value=expression(m.initializer);
            if(!typeFrom[raw]||value===null||typeof value==='object'&&!Object.hasOwn(value,'real'))fail(m,'Use a scalar literal default');
            field.default=value;
          }
          fields[m.name.text]=field;continue;
        }
        if(!ts.isMethodDeclaration(m)||!ts.isIdentifier(m.name)||m.modifiers?.some(m=>m.kind!==ts.SyntaxKind.StaticKeyword))fail(m,'Use a named instance or static method');
        if(Object.hasOwn(unit.routines,m.name.text))fail(m,'Duplicate method');
        routine(m,m.name.text,!m.modifiers?.some(m=>m.kind===ts.SyntaxKind.StaticKeyword));
      }
      if(Object.keys(fields).length||Object.values(unit.routines).some(isInstanceMethod))unit.collections={types:{[moduleName]:fields},inventories:{},arrays:{}};
      else delete unit.collections;
    }else if(ts.isFunctionDeclaration(node)){
      if(moduleName)fail(node,'Put routines inside the module class');
      const name=node.name?.text;
      if(!name)fail(node,'Name the function');
      if(name.startsWith('on_')){
        if(node.parameters.length||node.type?.getText(file)!=='void'||!node.body)fail(node,'Events have no parameters and return void');
        const event=decodeEvent(name);if(Object.hasOwn(unit.events,event))fail(node,'Duplicate event');
        unit.events[event]=body(node.body);
      }else routine(node,name);
    }else if(ts.isVariableStatement(node)&&(node.declarationList.flags&ts.NodeFlags.Const)){
      for(const d of node.declarationList.declarations){if(!ts.isIdentifier(d.name)||!d.initializer)fail(d,'Use a named constant');if(ts.isArrowFunction(d.initializer)){if(moduleName||Object.hasOwn(unit.routines,d.name.text))fail(d,'Use a unique arrow function');routine(d.initializer,d.name.text,false,true);continue;}const v=expression(d.initializer);if(v===null||typeof v==='object'&&!Object.hasOwn(v,'real'))fail(d,'Use a scalar literal');unit.constants[d.name.text]=v;}
    }else fail(node,'Only imports, constants, event functions and Studio module classes are allowed');
  }
  if(moduleName&&!foundClass)fail(file,'The Studio module requires its class');
  // Initial properties are not execution code. Preserve them while round-tripping.
  for(const [event,initial] of Object.entries(config.initial??{})){
    if(!Array.isArray(initial)||initial.some(row=>row.op!=='init_properties'))fail(file,'Invalid initial property metadata');
    if(initial.length)unit.events[event]=[...initial,...(unit.events[event]??[])];
  }
  validateV3Routines(unit);return unit;
}

export {recursiveRoutines} from './routines.mjs';

// Preserve author formatting when it still represents the current block tree.
export function v3SourceFor(unit,moduleName=''){
  if(typeof unit.v3Source==='string'){
    try{const parsed=parseV3(unit.v3Source,{moduleName,original:unit});if(formatV3(parsed,moduleName)===formatV3(unit,moduleName))return stripLegacyMetadata(unit.v3Source);}catch{}
  }
  return formatV3(unit,moduleName);
}

export const stripLegacyMetadata=source=>source.replace(/^[ \t]*\/\/ @gw-(?:config|layout|cache) .*?(?:\r?\n|$)/gm,'');
