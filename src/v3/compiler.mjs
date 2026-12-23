// Lower Blockly's typed event model into resumable AssemblyScript functions.
// Every suspension point has an explicit PC. No guest heap or call stack is
// part of the save format; only the host-owned typed slots are persistent.
import { commands, queries, scalar, scopeType, receiverParams, isInstanceMethod } from './api.mjs';
import {v3SourceFor,parseV3,v3Locations,recursiveRoutines} from './source.mjs';
import {physicsArgumentDefault} from '../physics-units.mjs';
import {scriptType} from '../script-types.mjs';
import {compileScript} from '../script.mjs';
import {propertyType,validateCollections,inventoryTypes} from '../collections.mjs';
import {Blocks, valueInput, messageInputs, entityGroups, cloneScopes, entityQueryFor, reporters, entityQueries} from '../schema.mjs';
const binary={add:'+',subtract:'-',multiply:'*',divide:'/',integer_divide:'/',remainder:'%',equal:'==',not_equal:'!=',less:'<',less_equal:'<=',greater:'>',greater_equal:'>=',and:'&&',or:'||',bit_and:'&',bit_or:'|',bit_xor:'^',shift_left:'<<',shift_right:'>>'};
const quote=JSON.stringify;
const localScope = scope=>scope==='local'||scope.startsWith('local_');
const isNumeric = type=>type==='integer'||type==='real';
const defaultValue = type=>type==='string'?'':type==='boolean'?false:type==='real'?{real:0}:0;

// PC maps describe the authored statement (including inlined module bodies),
// not the AS optimizer's machine instructions. Canonical text is used when
// the caller has no original file text, e.g. a generated Blockly seed.
function sourceLabels(unit,owner,labels){
  const path=unit.sourcePath??(owner==='game'?'scripts/game.ws':owner.startsWith('module:')?'scripts/modules/'+owner.slice(7)+'.ws':owner.startsWith('entity:')?'scripts/sprites/'+owner.slice(7)+'.ws':owner.startsWith('room:')?'scripts/rooms/'+owner.slice(5)+'.ws':owner.startsWith('tile:')?'scripts/tiles/'+owner.slice(5)+'.ws':owner);
  let source,parsed;
  const moduleName=owner.startsWith('module:')?owner.slice(7):'';
  try{source=v3SourceFor(unit,moduleName);parsed=parseV3(source,{moduleName,original:unit});}catch{return;}
  const lines=source.split('\n');
  function visit(node,other){
    if(!node||typeof node!=='object'||!other||typeof other!=='object')return;
    const location=v3Locations.get(other);
    if(location&&node.op){
      const line=source.slice(0,location.from).split('\n').length;
      labels.set(node,{file:path.replace(/\.(ws|cbor|json5)$/i,'.as'),line,text:lines[line-1].trim().slice(0,512),op:node.op});
    }
    for(const key of Object.keys(node))if(key!=='source'&&key!=='layout')visit(node[key],other[key]);
  }
  visit(unit,parsed);
}
export function lowerV3(unit,{modules={},owner='script',registry,engineBridge=false,eventFilter}={}){
  const imports=new Map(), functions=[], events={}, active=new Set(), types=new Map(), valueFunctions=new Map();
  const labels=new WeakMap();
  sourceLabels(unit,owner,labels);
  for(const [id,module] of Object.entries(modules))sourceLabels(module,'module:'+id,labels);
  let script=unit, scriptOwner=owner, serial=0, bind=new Map(), selectedEntity, contactEntity, receiver;
  function external(name,types,result='void',bridge){
    if(types.some(t=>!scalar[t])||(result!=='void'&&!scalar[result]))throw Error('Unsupported API signature: '+name);
    const key=JSON.stringify([name,types,result,bridge]);
    if(!imports.has(key))imports.set(key,{id:'api_'+imports.size,name,types,result,...(bridge?{bridge}:{})});
    return imports.get(key).id;
  }
  function invoke(name,args,result='void',bridge){
    return {type:result,code:external(name,args.map(a=>a.type),result,bridge)+'('+args.map(a=>a.code).join(', ')+')'};
  }
  const scopeFor=type=>({integer:'local',real:'local_real',boolean:'local_bool',string:'local_string'})[type];
  const argument=(i,type)=>({scope:scopeFor(type),get:'__gw_v3_arg_'+i});
  function bridgeValue(value,type){
    if(!engineBridge)return undefined;
    const event=compileScript({events:{tick:[{op:'set',scope:scopeFor(type),name:'__gw_v3_result',value}]}},{},undefined,registry).events.tick;
    return event;
  }
  function bridgeCommand(block,args){
    if(!engineBridge)return undefined;
    const raw=block.op==='set_room_exit'&&(block.seamless??true)===true?Blocks[block.op][1].slice(0,2):Blocks[block.op][1];
    const leaf={op:block.op};
    for(const [i,[key,type,fallback]] of raw.entries()){
      // Name/choice operands are resolved at compile time. The command
      // receives evaluated scalar operands through dedicated bridge registers.
      const v=block[key]??physicsArgumentDefault(block.op,key,fallback,registry?.pixelUnits);
      const fixedIndex=block.op==='inventory_set'&&block.inventory==='game'&&key==='index'&&v===1;
      leaf[key]=!fixedIndex&&(valueInput(type)||messageInputs[block.op]===key&&typeof v!=='string')?argument(i,args[i].type):v;
    }
    return compileScript({events:{tick:[leaf]}},{},undefined,registry).events.tick;
  }
  function convert(v,type){
    if(type==='value'||type===undefined||type===v.type)return v;
    if(type==='numeric'&&isNumeric(v.type))return v;
    if(type==='real'&&v.type==='integer')return {type,code:'f64('+v.code+')'};
    if(type==='boolean'&&isNumeric(v.type))return {type,code:'('+v.code+' != 0)'};
    throw Error('Expected '+type+', got '+v.type);
  }
  const literal=(type,code)=>({type,code});
  const text=s=>literal('string',quote(s));
  function key(scope,name){
    if(typeof name!=='string'||name.length>64||!name.length)throw Error('Invalid state slot');
    return scope.startsWith('static')?'@static.'+new TextEncoder().encode(scriptOwner).length+':'+scriptOwner+':'+name:name;
  }
  const stateGet=(scope,name)=>invoke('state.get.'+(localScope(scope)?'local':scope.startsWith('static')?'static':scope==='flag'?'flag':'global'),[text(key(scope,name))],scopeType(scope));
  const stateSet=(scope,name,v)=>invoke('state.set.'+(localScope(scope)?'local':scope.startsWith('static')?'static':scope==='flag'?'flag':'global'),[text(key(scope,name)),convert(v,scopeType(scope))]).code+';';
  const tempGet=(name,type='integer')=>invoke('frame.get',[text(name)],type);
  const tempSet=(name,v)=>invoke('frame.set',[text(name),v]).code+';';
  function routine(name,args){
    const parts=name.split('.');
    const target=parts.length===2?modules[parts[0]]:script;
    if(parts.length>2||!target||(parts.length===2&&!script.imports?.includes(parts[0])))throw Error('Import module for '+name);
    const r=target.routines?.[parts.at(-1)];
    if(!r||args.length!==r.params.length)throw Error('Invalid routine call '+name);
    const id=parts.length===2?'module:'+parts[0]:scriptOwner;
    const cls=isInstanceMethod(r)?id.startsWith('module:')?id.slice(7):null:null;
    if(isInstanceMethod(r)&&(!cls||!target.collections?.types?.[cls]))throw Error('Instance method requires a Studio module class');
    return {r,target,id,cls,name:parts.at(-1),args:args.map((v,i)=>convert(v,r.paramTypes?.[i]??'integer'))};
  }
  function inRoutine(call,fn){
    const previous=[script,scriptOwner,bind,selectedEntity,contactEntity,receiver];
    active.add(call.r);script=call.target;scriptOwner=call.id;bind=new Map(call.r.params.map((name,i)=>[name,call.args[i]]));selectedEntity=contactEntity=undefined;
    receiver=call.cls?{cls:call.cls,inventory:call.args[0],handle:call.handle}:undefined;
    if(receiver)bind.set(receiverParams[1],invoke('instance.index',[receiver.inventory,receiver.handle,text(receiver.cls)],'integer'));
    try{return fn(call.r);}finally{[script,scriptOwner,bind,selectedEntity,contactEntity,receiver]=previous;active.delete(call.r);}
  }
  function commandCode(b){
          let spec=commands[b.op];
          if(b.op==='set_room_exit'&&(b.seamless??true)===true)spec=spec.slice(0,2);
          if(!spec)throw Error('Unsupported V3 block '+b.op);
          const args=spec.map(f=>{
            const value=expression(b[f.key]??physicsArgumentDefault(b.op,f.key,f.defaultValue??defaultValue(f.type),registry?.pixelUnits));
            let type=f.type;
            if(type==='value'){
              const collections=registry?.collections??validateCollections(unit.collections);
              if(b.op.startsWith('array_'))type=collections.arrays[b.array];
              if(b.op==='inventory_set')type=registry?.propertyAliases?.[b.inventory]?.[b.property]?.type??propertyType(collections,b.inventory,b.property);
            }
            return convert(value,type);
          });
          return invoke('command.'+b.op,args,'void',bridgeCommand(b,args)).code+'; ';
  }
  function valueCall(call,procedure=false){
    let compiled=valueFunctions.get(call.r);
    if(!compiled){
      const name='routine_'+serial++,parameters=call.args.map((a,i)=>literal(a.type,'p'+i));
      const handle=call.cls?literal('integer','receiver'):undefined;
      const setup=call.cls?'let receiver: i64 = '+invoke('instance.bind',[parameters[0],parameters[1],text(call.cls)],'integer').code+'; ':'';
      const declared=procedure?'void':call.r.returnType;
      if(!declared&&active.has(call.r))throw Error('Recursive functions require an explicit scalar return type');
      if(declared&&declared!=='void'&&!scalar[declared])throw Error('Expected a scalar return type');
      if(declared){compiled={name,type:declared};valueFunctions.set(call.r,compiled);}
      const result=inRoutine({...call,args:parameters,handle},r=>{
        if(declared){
          const rows=r.body??[{op:'return',value:r.result}];
          if(declared!=='void'&&!alwaysReturns(rows))throw Error('Value function must return a value on every path');
          return {type:declared,code:syncBody(rows,declared)+(declared==='void'?'callDepth--;':'unreachable();')};
        }
        const result=expression(r.result);
        return {type:result.type,code:'return '+result.code+';'};
      });
      compiled={name,type:result.type};valueFunctions.set(call.r,compiled);
      functions.push('function '+name+'('+parameters.map(p=>p.code+': '+scalar[p.type]).join(', ')+'): '+(scalar[result.type]??'void')+' { '+(declared?'if (++callDepth > 128 || --functionFuel < 0) unreachable(); ':'')+setup+result.code+' }');
    }
    return literal(compiled.type,compiled.name+'('+call.args.map(a=>a.code).join(', ')+')');
  }
  function alwaysReturns(rows){
    return rows.some(b=>b.op==='return'&&Object.hasOwn(b,'value')||
      b.op==='if'&&alwaysReturns(b.body??[])&&alwaysReturns(b.otherwise??[])||
      b.op==='match'&&b.arms.some(a=>a.patterns===null)&&b.arms.every(a=>alwaysReturns(a.body??[])));
  }
  // Synchronous value functions use real WASM stack locals. They cannot wait:
  // the engine only serializes resumable event frames, not WASM stacks.
  function syncBody(rows,resultType,loop=false){
    const outer=bind,locals=new Set();bind=new Map(bind);let code='';
    try{
      for(const b of rows){
        code+='if (--functionFuel < 0) unreachable(); ';
        if(b.op==='return'){
          if(resultType==='void'){if(Object.hasOwn(b,'value'))throw Error('Procedure cannot return a value');code+='callDepth--; return; ';continue;}
          if(!Object.hasOwn(b,'value'))throw Error('Return a value from this function');
          const result=convert(expression(b.value),resultType),slot='result_'+serial++;
          code+='let '+slot+': '+scalar[resultType]+' = '+result.code+'; callDepth--; return '+slot+'; ';
        }else if(b.op==='let'){
          if(locals.has(b.name))throw Error('Duplicate local '+b.name);
          locals.add(b.name);const v=expression(b.value),slot='local_'+serial++;
          code+='let '+slot+': '+scalar[v.type]+' = '+v.code+'; ';bind.set(b.name,literal(v.type,slot));
        }else if(b.op==='if'){
          code+='if ('+convert(expression(b.condition),'boolean').code+') { '+syncBody(b.body,resultType,loop)+' } else { '+syncBody(b.otherwise??[],resultType,loop)+' } ';
        }else if(b.op==='while'){
          code+='while ('+convert(expression(b.condition),'boolean').code+') { if (--functionFuel < 0) unreachable(); '+syncBody(b.body,resultType,true)+' } ';
        }else if(b.op==='repeat'){
          const n='repeat_'+serial++;
          code+='for (let '+n+' = '+convert(expression(b.times),'integer').code+'; '+n+' > 0; '+n+'--) { if (--functionFuel < 0) unreachable(); '+syncBody(b.body,resultType,true)+' } ';
        }else if(b.op==='for_range'){
          const i='range_'+serial++,last=i+'_end',step=i+'_step';
          const first=convert(expression(b.first??1),'integer').code,end=convert(expression(b.last??10),'integer').code,inc=convert(expression(b.step??1),'integer').code;
          const previous=bind;bind=new Map(bind).set(b.name,literal('integer',i));
          const body=syncBody(b.body,resultType,true);bind=previous;
          code+='let '+last+' = '+end+', '+step+' = '+inc+'; for (let '+i+' = '+first+'; '+step+' != 0 && ('+step+' > 0 ? '+i+' <= '+last+' : '+i+' >= '+last+'); '+i+' += '+step+') { if (--functionFuel < 0) unreachable(); '+body+' } ';
        }else if(b.op==='match'){
          const subject=expression(b.subject),slot='match_'+serial++;
          code+='let '+slot+': '+scalar[subject.type]+' = '+subject.code+'; ';
          for(const [i,arm] of b.arms.entries()){
            if(arm.patterns===null){code+=(i?'else ':'')+'{ '+syncBody(arm.body,resultType,loop)+' } ';continue;}
            const test=arm.patterns.map(p=>slot+' == '+convert(expression(p),subject.type).code).join(' || ');
            code+=(i?'else ':'')+'if ('+test+') { '+syncBody(arm.body,resultType,loop)+' } ';
          }
        }else if(b.op==='break'||b.op==='continue'){
          if(!loop)throw Error(b.op+' must be in a loop');code+=b.op+'; ';
        }else if(b.op==='set'||b.op==='change'){
          const v=b.op==='set'?expression(b.value):expression({calc:'add',left:{get:b.name,scope:b.scope},right:b.value});
          code+=stateSet(b.scope,b.name,v);
        }else if(b.op==='inventory_set'&&receiver&&b.inventory===receiver.cls&&b.index?.param===receiverParams[1]){
          const type=propertyType(registry?.collections??validateCollections({types:script.collections.types,inventories:{[receiver.cls]:[receiver.cls]}}),receiver.cls,b.property);
          code+=invoke('instance.set',[receiver.inventory,receiver.handle,text(receiver.cls),text(b.property),convert(expression(b.value),type)]).code+'; ';
        }else if(b.op==='call'){
          const call=routine(b.name,b.args.map(expression));
          if(!call.r.body||call.r.returnType)throw Error('Expected a procedure');
          code+=valueCall(call,true).code+'; ';
        }else if(b.op==='wait'||b.op==='wait_seconds')throw Error('A synchronous value function or recursive procedure cannot suspend');
        else if(commands[b.op]&&!['spawn','fire_projectile','draw_hud_sprite','draw_background_sprite','draw_text','set_hud_font','set_room_background_image','set_room_shader'].includes(b.op)){
          code+=commandCode(b);
        }else throw Error('Unsupported synchronous block '+b.op+'; use a resumable event or procedure');

      }
      return code;
    }finally{bind=outer;}
  }
  function expression(v){
    if(typeof v==='string')return text(v);
    if(typeof v==='boolean')return literal('boolean',String(v));
    if(typeof v==='number'&&Number.isSafeInteger(v))return literal('integer','i64('+v+')');
    if(typeof v==='number'&&Number.isFinite(v)&&!Number.isInteger(v))return literal('real','f64('+v+')');
    if(v&&typeof v==='object'&&Number.isFinite(v.real))return literal('real','f64('+v.real+')');
    if(!v||typeof v!=='object')throw Error('Unsupported V3 expression');
    if(v.contact===true||v.selectedEntity===true){
      const entity=v.contact?contactEntity:selectedEntity;
      if(!entity)throw Error('Entity reference must be inside its iterator');
      return entity;
    }
    if(v.get!=null)return stateGet(v.scope,v.get);
    if(v.param){
      const binding=bind.get(v.param);
      if(!binding||binding.enum)throw Error('Expected scalar binding '+v.param);
      return binding;
    }
    if(v.variant){
      const {type,entry}=scriptType(script,types,v);
      if(type.kind!=='bitflags'||v.args.length)throw Error('Use an enum in let or match');
      return expression(2**entry.tag);
    }
    if(v.item!=null)return invoke('item.count',[text(v.item)],'integer',bridgeValue(v,'integer'));
    if(v.call?.startsWith('math.')&&!script.imports?.includes('math')&&!queries[v.call]){
      return expression({calc:v.call.slice(5),left:v.args[0],right:v.args[1]});
    }
    if(v.constant!=null){const constant=script.constants?.[v.constant]??registry?.constants?.[v.constant];if(constant===undefined)throw Error('Unknown constant '+v.constant);return expression(constant);}
    if(v.actor){const q=queries['actor.'+v.actor];if(!q)throw Error('Unknown actor reading');return invoke('actor.'+v.actor,[],q.type,bridgeValue(v,q.type));}
    for(const k of ['button','action','pressed','released'])if(v[k])return invoke(k,[text(v[k])],'boolean',bridgeValue(v,'boolean'));
    if(v.text!=null)return invoke('text.lookup',[text(v.text)],'string',bridgeValue(v,'string'));
    if(v.call){
      if(v.call==='inventory.get'&&receiver&&v.args[0]===receiver.cls&&v.args[1]?.param===receiverParams[1]){
        const result=propertyType(registry?.collections??validateCollections({types:script.collections.types,inventories:{[receiver.cls]:[receiver.cls]}}),receiver.cls,v.args[2]);
        if(!scalar[result])throw Error('Select a scalar instance field');
        return invoke('instance.get',[receiver.inventory,receiver.handle,text(receiver.cls),text(v.args[2])],result);
      }
      if(v.call==='item_key')return text(v.args[0]);
      if(v.call.startsWith('entity.')&&!script.imports?.includes('entity')){
        const normalized=entityQueryFor(v.call.slice(7),v.args);
        if(normalized.name!==v.call.slice(7)||normalized.args!==v.args)return expression({...v,call:'entity.'+normalized.name,args:normalized.args});
      }
      const args=v.args.map(expression),q=script.imports?.includes(v.call.split('.')[0])?undefined:queries[v.call];
      if(q){
        if(args.length!==q.args.length)throw Error('Incorrect query argument count: '+v.call);
        let converted=args.map((a,i)=>convert(a,q.args[i]));
        const numericType=converted.some((a,i)=>q.args[i]==='numeric'&&a.type==='real')?'real':'integer';
        if(reporters[v.call])converted=converted.map((a,i)=>q.args[i]==='numeric'?convert(a,numericType):a);
        const collections=registry?.collections??validateCollections(unit.collections);
        let result=q.type==='numeric'?numericType:q.type;
        if(v.call==='array.at')result=collections.arrays[v.args[0]];
        if(v.call==='inventory.get')result=registry?.propertyAliases?.[v.args[0]]?.[v.args[2]]?.type??propertyType(collections,v.args[0],v.args[2]);
        if(!scalar[result])throw Error('Expected a declared scalar collection property: '+v.call);
        return invoke(v.call,converted,result,bridgeValue({call:v.call,args:v.args.map((a,i)=>typeof a==='string'||(v.call.startsWith('inventory.')&&i===1&&a===1)?a:argument(i,converted[i].type))},result));
      }
      const call=routine(v.call,args);
      if(call.r.body&&!call.r.returnType)throw Error('Procedure cannot return a value');
      return valueCall(call);

    }
    if(v.calc){
      let a=expression(v.left);
      if(v.calc==='not')return literal('boolean','!('+convert(a,'boolean').code+')');
      if(v.calc==='bit_not')return literal('integer','~('+convert(a,'integer').code+')');
      if(v.calc==='negate')return literal(a.type,'-('+a.code+')');
      if(v.calc==='to_real')return convert(a,'real');
      if(v.calc==='to_integer')return literal('integer','i64('+a.code+')');
      if(v.calc==='copy')return a;
      if(v.calc==='abs')return literal(a.type,'abs('+a.code+')');
      if(['floor','ceil','round','trunc'].includes(v.calc)){
        if(a.type==='integer')return a;
        if(v.calc==='round'){const name='round_'+serial++;functions.push('function '+name+'(x: f64): i64 { return i64(Math.sign(x) * Math.floor(Math.abs(x) + 0.5)); }');return literal('integer',name+'('+a.code+')');}
        return literal('integer','i64(Math.'+v.calc+'('+convert(a,'real').code+'))');
      }
      if(['sqrt','sin','cos','tan','asin','acos','atan','log','exp'].includes(v.calc)){
        let value=convert(a,'real').code;
        if(['sin','cos','tan'].includes(v.calc))value='('+value+' * (Math.PI / 180.0))';
        let code='Math.'+v.calc+'('+value+')';
        if(['asin','acos','atan'].includes(v.calc))code='('+code+' * (180.0 / Math.PI))';
        return literal('real',code);
      }
      if(['min','max','pow','atan2'].includes(v.calc)){
        let b=expression(v.right);
        if(['pow','atan2'].includes(v.calc)||a.type==='real'||b.type==='real'){a=convert(a,'real');b=convert(b,'real');}
        if(a.type!==b.type||!isNumeric(a.type))throw Error('Expected numeric operands');
        let code=(['min','max'].includes(v.calc)?v.calc:'Math.'+v.calc)+'('+a.code+', '+b.code+')';
        if(v.calc==='atan2')code='('+code+' * (180.0 / Math.PI))';
        return literal(a.type,code);
      }
      const op=binary[v.calc];
      if(!op)throw Error('Unsupported V3 math '+v.calc);
      let b=expression(v.right);
      if(['and','or'].includes(v.calc)){a=convert(a,'boolean');b=convert(b,'boolean');return literal('boolean','bool(i32('+a.code+') '+(v.calc==='and'?'&':'|')+' i32('+b.code+'))');}
      else if(a.type!==b.type&&isNumeric(a.type)&&isNumeric(b.type)){a=convert(a,'real');b=convert(b,'real');}
      if(a.type!==b.type)throw Error('Operands have different types');
      const result=['equal','not_equal','less','less_equal','greater','greater_equal','and','or'].includes(v.calc)?'boolean':a.type;
      if(v.calc==='divide'||v.calc==='integer_divide')return invoke('math.'+v.calc,[a,b],result);
      return literal(result,'('+a.code+' '+op+' '+b.code+')');
    }
    throw Error('Unsupported V3 expression '+JSON.stringify(v));
  }
  for(const [event,rows] of Object.entries(unit.events??{})){
    if(eventFilter!=null&&event!==eventFilter)continue;
    const cases=[],debug=[];
    let statement;
    const add=code=>{if(cases.length>=4096)throw Error('V3 event exceeds 4096 states');cases.push(code);debug.push(labels.get(statement)??{file:scriptOwner,line:0,text:'',op:statement?.op??'continuation'});return cases.length-1;};
    const go=n=>'pc = '+n+'; break;';
    // Lexical slots are allocated before building the reverse control-flow graph.
    // Every expression sees only bindings introduced before it in this scope.
    function capture(value){
      const existing=value?.param&&bind.get(value.param);
      if(existing?.enum)return {binding:existing,code:''};
      const variant=value?.variant&&scriptType(script,types,value);
      if(variant?.type.kind==='enum'){
        const {type,entry}=variant;
        if(value.args.length!==entry.fields.length)throw Error('Incorrect enum payload size');
        const slot='enum_'+serial++,fields=entry.fields.map((t,i)=>({name:slot+'_'+i,value:convert(expression(value.args[i]),t)}));
        return {binding:{enum:type,tag:tempGet(slot),fields:Array.from({length:type.width-1},(_,i)=>slot+'_'+i)},code:tempSet(slot,expression(entry.tag))+fields.map(f=>tempSet(f.name,f.value)).join('')};
      }
      const v=expression(value),slot='let_'+serial++;
      return {binding:tempGet(slot,v.type),code:tempSet(slot,v)};
    }
    function sequence(rows,next,loop,returnTo=-1){
      const outer=bind, previousStatement=statement, contexts=[], locals=new Set();
      bind=new Map(outer);
      try{
      for(const b of rows){
        const context={bindings:bind};
        contexts.push(context);
        if(b.op==='let'){
          if(locals.has(b.name)||b.name==='_')throw Error('Duplicate local '+b.name);
          locals.add(b.name);
          context.capture=capture(b.value);
          bind=new Map(bind).set(b.name,context.capture.binding);
        }
      }
      for(let i=rows.length-1;i>=0;i--){
        const b=rows[i];
        statement=b;
        bind=contexts[i].bindings;
        if(b.op==='let'){
          next=add(contexts[i].capture.code+go(next));continue;
        }
        if(b.op==='init_properties'){continue;} // Engine metadata, not a guest event.
        if(b.op==='if'){
          const yes=sequence(b.body,next,loop,returnTo),no=sequence(b.otherwise??[],next,loop,returnTo);
          next=add('pc = '+convert(expression(b.condition??false),'boolean').code+' ? '+yes+' : '+no+'; break;');
        }else if(b.op==='while'){
          const test=add('');
          const body=sequence(b.body,test,{exit:next,again:test},returnTo);
          cases[test]='pc = '+convert(expression(b.condition??false),'boolean').code+' ? '+body+' : '+next+'; break;';
          next=test;
        }else if(b.op==='for_contact'||b.op==='for_entity'){
          const slot='entity_'+serial++,cursor=tempGet(slot),isContact=b.op==='for_contact',test=add('');
          let initialize=tempSet(slot,expression(0)),advance;
          const previous=isContact?contactEntity:selectedEntity;
          if(isContact){
            advance=invoke('iterator.contact',[cursor],'integer');
            contactEntity=cursor;
          }else{
            const group=entityGroups.indexOf(b.by),scope=cloneScopes.indexOf(b.clones??'all');
            const selector=b.by==='players'?9:group===2?6:group*3+scope;
            if(selector<0||selector>9||b.by!=='players'&&group<0)throw Error('Invalid entity selector');
            const key=b.by==='players'?expression(0):convert(expression(b.match),group===2?'integer':'string');
            initialize+=tempSet(slot+'_key',key)+tempSet(slot+'_limit',invoke('iterator.limit',[],'integer'))+tempSet(slot+'_room',invoke('iterator.room',[],'integer'));
            const room=tempGet(slot+'_room');
            advance=invoke('iterator.entity',[expression(selector),cursor,tempGet(slot+'_limit'),room,tempGet(slot+'_key',key.type)],'integer');
            selectedEntity=invoke('iterator.selected',[cursor,room],'integer');
          }
          const body=sequence(b.body??[],test,{exit:next,again:test},returnTo);
          if(isContact)contactEntity=previous;else selectedEntity=previous;
          cases[test]=tempSet(slot,advance)+'pc = '+cursor.code+' != 0 ? '+body+' : '+next+'; break;';
          next=add(initialize+go(test));
        }else if(b.op==='for_range'){
          const slot='range_'+serial++,counter=tempGet(slot),last=tempGet(slot+'_end'),step=tempGet(slot+'_step');
          const init=tempSet(slot,convert(expression(b.first??1),'integer'))+tempSet(slot+'_end',convert(expression(b.last??10),'integer'))+tempSet(slot+'_step',convert(expression(b.step??1),'integer'));
          const test=add(''),inc=add('');
          const parent=bind;bind=new Map(bind).set(b.name,counter);
          const body=sequence(b.body??[],inc,{exit:next,again:inc},returnTo);
          bind=parent;
          cases[test]='pc = ('+step.code+' != 0 && ('+step.code+' > 0 ? '+counter.code+' <= '+last.code+' : '+counter.code+' >= '+last.code+')) ? '+body+' : '+next+'; break;';
          cases[inc]=tempSet(slot,literal('integer',counter.code+' + '+step.code))+go(test);
          next=add(init+go(test));
        }else if(b.op==='match'){
          const {binding:subject,code}=capture(b.subject),end=next,parent=bind;
          for(let j=b.arms.length-1;j>=0;j--){
            const arm=b.arms[j];
            if(arm.patterns===null){
              if(j!==b.arms.length-1)throw Error('Wildcard must come last');
              next=sequence(arm.body,end,loop,returnTo);continue;
            }
            const tests=[];
            bind=new Map(parent);
            for(const pattern of arm.patterns){
              if(subject.enum){
                const {type,entry}=scriptType(script,types,pattern);
                if(type!==subject.enum||pattern.args.length!==entry.fields.length)throw Error('Invalid enum pattern');
                for(const [k,arg] of pattern.args.entries())if(arg.param!=='_'){
                  if(arm.patterns.length!==1||!arg.param)throw Error('Use a single pattern for payload bindings');
                  bind.set(arg.param,tempGet(subject.fields[k]??'unused_payload',entry.fields[k]));
                }
                tests.push(subject.tag.code+' == '+entry.tag);
              }else{
                const v=expression(pattern);
                if(v.type!==subject.type)throw Error('Match patterns must have the same type');
                tests.push(subject.code+' == '+v.code);
              }
            }
            const body=sequence(arm.body,end,loop,returnTo);
            bind=parent;
            next=add('pc = ('+tests.join(' || ')+') ? '+body+' : '+next+'; break;');
          }
          next=add(code+go(next));
        }else if(b.op==='repeat'){
          const slot='repeat_'+serial++,test=add(''),dec=add('');
          const body=sequence(b.body,dec,{exit:next,again:dec},returnTo);
          cases[test]='pc = '+tempGet(slot).code+' > 0 ? '+body+' : '+next+'; break;';
          cases[dec]=tempSet(slot,literal('integer',tempGet(slot).code+' - 1'))+go(test);
          next=add(tempSet(slot,convert(expression(b.times??1),'integer'))+go(test));
        }else if(b.op==='break'||b.op==='continue'){
          if(!loop)throw Error(b.op+' must be in a loop');
          next=add(go(b.op==='break'?loop.exit:loop.again));
        }else if(b.op==='return'){if(Object.hasOwn(b,'value'))throw Error('Only a value function can return a value');next=add(go(returnTo));}
        else if(b.op==='wait'||b.op==='wait_seconds'){
          const arg=expression(b.op==='wait'?b.ticks:b.seconds);
          const ticks=b.op==='wait'?convert(arg,'integer'):literal('integer','i64(Math.ceil('+convert(arg,'real').code+' * 60.0))');
          const resume=next===-1?add('return -1;'):next;
          next=add(invoke('sleep',[ticks]).code+'; return '+resume+';');
        }else if(b.op==='set'||b.op==='change'){
          const v=b.op==='set'?expression(b.value):expression({calc:'add',left:{get:b.name,scope:b.scope},right:b.value});
          next=add(stateSet(b.scope,b.name,v)+go(next));
        }else if(b.op==='inventory_set'&&receiver&&b.inventory===receiver.cls&&b.index?.param===receiverParams[1]){
          const type=propertyType(registry?.collections??validateCollections({types:script.collections.types,inventories:{[receiver.cls]:[receiver.cls]}}),receiver.cls,b.property);
          next=add(invoke('instance.set',[receiver.inventory,receiver.handle,text(receiver.cls),text(b.property),convert(expression(b.value),type)]).code+'; '+go(next));
        }else if(b.op==='call'){
          const call=routine(b.name,b.args.map(expression));
          if(!call.r.body||call.r.returnType)throw Error('Expected a procedure');
          if(recursiveRoutines(call.target).includes(call.name)){
            next=add(valueCall(call,true).code+'; '+go(next));continue;
          }
          if(active.has(call.r))throw Error('Recursive resumable procedure is not supported');
          const slots=call.args.map(a=>({name:'param_'+serial++,type:a.type}));
          const returnTo=next;
          const args=slots.map(s=>tempGet(s.name,s.type)),handleSlot=call.cls?'receiver_'+serial++:null;
          next=inRoutine({...call,args,handle:handleSlot?tempGet(handleSlot):undefined},r=>sequence(r.body,returnTo,undefined,returnTo));
          if(slots.length)next=add(slots.map((s,i)=>tempSet(s.name,call.args[i])).join(' ')+(handleSlot?tempSet(handleSlot,invoke('instance.bind',[args[0],args[1],text(call.cls)],'integer')):'')+go(next));
        }else if(b.op==='apply_shaders'||b.op==='apply_background_shaders'){
          const args=[],leaf={...b,passes:b.passes.map(pass=>({...pass,parameters:Object.fromEntries(Object.entries(pass.parameters??{}).map(([name,lanes])=>[name,lanes.map(v=>{
            if(typeof v==='number'||v?.real!==undefined)return v;
            const a=expression(v),i=args.push(a)-1;
            return argument(i,a.type);
          })]))}))};
          if(args.length>512)throw Error('Use up to 512 dynamic values per shader chain');
          const bridge=engineBridge?compileScript({events:{tick:[leaf]}},{},undefined,registry).events.tick:undefined;
          next=add(invoke('command.'+b.op,args,'void',bridge).code+'; '+go(next));
        }else {
          next=add(commandCode(b)+go(next));
        }
      }
      return next;
      }finally{bind=outer;statement=previousStatement;}
    }
    const entry=sequence(rows??[],-1,null);
    if(entry===-1)continue;
    const name='event_'+Object.keys(events).length;
    events[event]={export:name,entry,states:cases.length,debug};
    functions.push('export function '+name+'(pc: i32, budget: i32): i32 {\n  callDepth = 0; functionFuel = 10000;\n  while (budget-- > 0 && pc >= 0) {\n    consumed++;\n    switch (pc) {\n'+cases.map((code,i)=>'      case '+i+': { '+code+' }').join('\n')+'\n      default: unreachable();\n    }\n  }\n  return pc;\n}');
  }
  for(const [name,r] of Object.entries(unit.routines??{}))if(r.returnType||r.body&&recursiveRoutines(unit).includes(name)){
    const args=r.params.map((_,i)=>expression(defaultValue(r.paramTypes?.[i]??'integer')));
    valueCall(routine(name,args),!r.returnType);
  }
  const declarations=[...imports.values()].map(({id,types,result})=>'@external("gamewaffle", "'+id+'") declare function '+id+'('+types.map((t,i)=>'p'+i+': '+scalar[t]).join(', ')+'): '+(scalar[result]??'void')+';');
  return {source:[...declarations,'export let consumed: i32 = 0;','let callDepth: i32 = 0; let functionFuel: i32 = 10000;',...functions].join('\n\n'),manifest:{version:3,owner,events,warnings:recursiveRoutines(unit).map(name=>'Recursive function '+name+' (call depth limited to 128)'),imports:[...imports.values()]}};
}

export async function compileV3(unit,options){
  const lowered=lowerV3(unit,options);
  const {compileString}=await import('assemblyscript/asc');
  const result=await compileString(lowered.source,{optimizeLevel:2,shrinkLevel:1,runtime:'incremental',exportRuntime:true,initialMemory:1,maximumMemory:16});
  if(result.error)throw Error(result.stderr.toString()||result.error.message);
  return {...lowered,wasm:result.binary};
}
