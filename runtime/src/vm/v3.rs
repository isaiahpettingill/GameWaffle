// V3 guests execute their control flow and arithmetic in WebAssembly. The
// existing Rust engine owns all game state and services the versioned imports.
use super::*;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, rc::Rc};

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Scalar { Integer, Real, Boolean, String, Void }

#[derive(Deserialize)]
pub(super) struct EncodedGuest {
    #[serde(with = "serde_bytes")]
    wasm: Vec<u8>,
    entry: i32,
    states: usize,
    export: String,
    imports: Vec<EncodedImport>,
}

#[derive(Deserialize)]
struct EncodedImport {
    id: String,
    name: String,
    types: Vec<Scalar>,
    result: Scalar,
    bridge: Option<Box<Encoded>>,
}

#[derive(Clone, Serialize)]
struct Signature { id: String, name: String, types: Vec<Scalar>, result: Scalar }

struct Import { signature: Signature, bridge: Option<Rc<Program>> }

pub(super) struct Guest {
    pub entry: usize,
    pub states: usize,
    imports: Vec<Import>,
    backend: backend::GuestCode,
}

impl EncodedGuest {
    pub(super) fn hash_into(&self, hasher:&mut impl std::hash::Hasher){hasher.write(&self.wasm);hasher.write(self.export.as_bytes());for i in &self.imports{hasher.write(i.name.as_bytes());if let Some(b)=&i.bridge{hasher.write(&b.b);for n in &b.n{hasher.write(n.as_bytes());}for k in &b.k{hasher.write_i64(*k);}}}}
}

impl Guest {
    pub fn decode(raw: EncodedGuest, controls: &BTreeMap<String,u8>, layouts: &mut Layouts, locals: &mut Layout) -> Result<Self,String> {
        if raw.wasm.len()>1024*1024 || raw.states>4096 || raw.entry<0 || raw.entry as usize>=raw.states || raw.imports.len()>512 || !raw.export.starts_with("event_") {
            return Err("Invalid V3 guest limits".into());
        }
        let mut imports=Vec::new();
        for (index, item) in raw.imports.into_iter().enumerate() {
            if item.id!=format!("api_{index}") || item.types.len()>512 || item.types.contains(&Scalar::Void) {
                return Err("Invalid V3 import".into());
            }
            let bridge=item.bridge.map(|encoded| Program::decode_bridge(*encoded, controls, layouts, locals).map(Rc::new)).transpose()?;
            let signature=Signature{id:item.id,name:item.name,types:item.types,result:item.result};
            if bridge.is_none() && !matches!(signature.name.as_str(),
                "state.get.local"|"state.get.global"|"state.get.static"|"state.get.flag"|
                "state.set.local"|"state.set.global"|"state.set.static"|"state.set.flag"|
                "frame.get"|"frame.set"|"sleep"|"math.divide"|"math.integer_divide"|
                "iterator.contact"|"iterator.limit"|"iterator.room"|"iterator.entity"|"iterator.selected"|
                "instance.bind"|"instance.index"|"instance.get"|"instance.set") {
                return Err(format!("Unsupported V3 engine API: {}",signature.name));
            }
            imports.push(Import{signature,bridge});
        }
        let signatures=imports.iter().map(|i|i.signature.clone()).collect::<Vec<_>>();
        let backend=backend::GuestCode::new(&raw.wasm,&raw.export,&signatures)?;
        Ok(Self{entry:raw.entry as usize,states:raw.states,imports,backend})
    }

    pub(super) fn run(&self, machine: &mut Machine, cx: &mut Context<'_>) -> Result<bool,&'static str> {
        let budget=cx.fuel;
        let pc=machine.pc as i32;
        let mut call=|index:usize,args:Vec<Value>| -> Result<Option<Value>, &'static str> {
            let import=self.imports.get(index).ok_or("Unknown V3 import")?;
            if args.len()!=import.signature.types.len(){return Err("V3 import argument count");}
            if let Some(program)=&import.bridge {
                let mut bridge=Machine::new(program.clone(),machine.payload);
                bridge.damage=machine.damage;
                bridge.used_item=machine.used_item.clone();
                bridge.draw_style=machine.draw_style;
                bridge.shader_builder=machine.shader_builder.take();
                bridge.host_args=args;
                // A bridge is straight-line engine API preparation and one
                // invocation, never a guest scheduler or program interpreter.
                let original=cx.fuel;
                cx.fuel=program.code.len().max(1);
                let result=(||{
                    while let Some(instruction)=program.code.get(bridge.pc) {
                        if cx.fuel==0 || bridge.wake>cx.runtime.tick {return Err("V3 API operation attempted to suspend");}
                        (instruction.handler)(instruction,program,&mut bridge,cx,1)?;
                    }
                    Ok(bridge.host_result.take())
                })();
                cx.fuel=original;
                machine.draw_style=bridge.draw_style;
                machine.shader_builder=bridge.shader_builder;
                return result;
            }
            host(machine,cx,&import.signature,&args)
        };
        let (next,used)=self.backend.run(pc,budget as i32,&mut call).map_err(|_|"V3 WebAssembly execution failed")?;
        if used<0||used as usize>budget||next < -1 || next>=self.states as i32 {return Err("Invalid V3 continuation");}
        cx.fuel-=used as usize;
        machine.pc=if next == -1 {self.states}else{next as usize};
        Ok(next == -1)
    }
}

fn value_type(kind:Scalar,value:&Value) -> bool {
    match(kind,value){
        (Scalar::Integer,Value::Small(_))=>true,
        (Scalar::Boolean,Value::Small(0|1))=>true,
        (Scalar::Real,Value::Real(v))=>v.is_finite(),
        (Scalar::String,Value::Text(v))=>v.len()<=4096,
        _=>false,
    }
}
fn default_value(kind:Scalar)->Value {match kind{Scalar::String=>Value::Text(Rc::from("")),Scalar::Real=>Value::Real(0.),_=>Value::Small(0)}}
fn name_value(value:Option<&Value>)->Result<&str,&'static str>{
    match value {Some(Value::Text(name)) if !name.is_empty()&&name.len()<=256=>Ok(name),_=>Err("Invalid V3 slot name")}
}
fn host(machine:&mut Machine,cx:&mut Context<'_>,sig:&Signature,args:&[Value])->Result<Option<Value>,&'static str>{
    let name=sig.name.as_str();
    if name=="sleep" {
        let ticks=args.first().ok_or("Missing V3 wait duration")?.bounded_tick_count()?;
        machine.wake=cx.runtime.tick.saturating_add(ticks);
        return Ok(None);
    }
    if name.starts_with("instance.") {
        let id=name_value(args.first())?;
        let handle=match args.get(1){Some(Value::Small(n))=>*n,_=>return Err("Invalid instance identity")};
        let kind=name_value(args.get(2))?;
        let collections=&mut cx.runtime.game_properties.collections;
        if name=="instance.bind" {
            let index=handle.checked_sub(1).and_then(|n|usize::try_from(n).ok()).ok_or("Invalid instance index")?;
            return collections.bind_instance(id,index,kind).map(|handle|Some(Value::Small(handle)));
        }
        let index=collections.instance_index(id,handle,kind)?;
        if name=="instance.index" {return Ok(Some(Value::Small(index as i64+1)));}
        let path=name_value(args.get(3))?;
        if name=="instance.get" {return collections.query(3,id,index,path).map(Some);}
        if name=="instance.set" {
            let value=args.get(4).ok_or("Missing instance field value")?;
            collections.command(&cx.runtime.game.collections,120,id,index,path,value)?;
            return Ok(None);
        }
        return Err("Unknown instance API");
    }
    if name.starts_with("iterator.") {
        let room=i64::from(cx.runtime.room_entry);
        let number=|i:usize|match args.get(i){Some(Value::Small(n))=>Ok(*n),_=>Err("Invalid V3 iterator argument")};
        let value=match name{
            "iterator.contact"=>i64::from(cx.runtime.next_touching_entity(cx.id,u32::try_from(number(0)?).unwrap_or(0))),
            "iterator.limit"=>i64::from(cx.runtime.next.saturating_sub(1)),
            "iterator.room"=>room,
            "iterator.selected"=>if number(1)?==room{number(0)?}else{0},
            "iterator.entity"=>{
                use std::ops::Bound::{Excluded,Included};
                let selector=number(0)?;
                if !matches!(selector,0..=6|9){return Err("Invalid V3 entity selector");}
                let previous=u32::try_from(number(1)?).map_err(|_|"Invalid V3 entity cursor")?;
                let limit=u32::try_from(number(2)?).map_err(|_|"Invalid V3 entity limit")?;
                if number(3)?!=room||previous>=limit{0}else{
                    let key=args.get(4).ok_or("Missing V3 entity key")?;
                    let label=match key{Value::Text(name)=>name.as_ref(),_=>""};
                    let runtime=&cx.runtime;
                    runtime.entity_ids.range((Excluded(previous),Included(limit)))
                        .map(|id|&runtime.actors[id])
                        .find(|actor|{
                            if selector==9{return actor.player.is_some_and(|slot|runtime.connected_players&(1<<slot)!=0);}
                            if selector==6{return actor.clone_source==Some(entity_id(key));}
                            let matches=match selector%3{1=>actor.clone_source.is_none(),2=>actor.clone_source.is_some(),_=>true};
                            matches&&if selector<3{actor.sprite.as_deref()==Some(label)}else{runtime.has_component(actor,label)}
                        }).map_or(0,|actor|i64::from(actor.id))
                }
            },
            _=>return Err("Unknown V3 iterator"),
        };
        return Ok(Some(Value::Small(value)));
    }
    if name=="frame.get"||name=="frame.set" {
        let slot=name_value(args.first())?;
        let kind=if name=="frame.get"{sig.result}else{*sig.types.get(1).ok_or("Missing V3 frame value")?};
        if name=="frame.get"{
            let bits=*machine.v3_slots.get(slot).unwrap_or(&0);
            let value=match kind{
                Scalar::String=>Value::Text(Rc::from(machine.v3_text_slots.get(slot).map(String::as_str).unwrap_or(""))),
                Scalar::Real=>Value::Real(f64::from_bits(bits as u64)),
                Scalar::Integer|Scalar::Boolean=>Value::Small(bits),
                _=>return Err("Invalid V3 frame type"),
            };
            return value_type(kind,&value).then_some(Some(value)).ok_or("Invalid V3 frame value");
        }
        let value=args.get(1).ok_or("Invalid V3 frame value")?;
        if !value_type(kind,value){return Err("Invalid V3 frame type");}
        if machine.v3_slots.len()+machine.v3_text_slots.len()>=4096&&!machine.v3_slots.contains_key(slot)&&!machine.v3_text_slots.contains_key(slot){return Err("V3 frame slot limit");}
        match value {
            Value::Text(text)=>{machine.v3_text_slots.insert(slot.into(),text.to_string());},
            Value::Real(real)=>{machine.v3_slots.insert(slot.into(),real.to_bits() as i64);},
            Value::Small(n)=>{machine.v3_slots.insert(slot.into(),*n);},
            _=>return Err("Invalid V3 frame value"),
        }
        return Ok(None);
    }
    if matches!(name,"math.divide"|"math.integer_divide"){
        return match args{
            [Value::Small(a),Value::Small(b)] if name=="math.integer_divide"&&*b==0=>Err("Integer division by zero"),
            [Value::Small(a),Value::Small(b)]=>Ok(Some(Value::Small(if *b==0{0}else{a.wrapping_div(*b)}))),
            [Value::Real(a),Value::Real(b)]=>real_result(if *b==0.{0.}else{a/b}).map(Some),
            _=>Err("Invalid V3 division"),
        };
    }
    let mut pieces=name.split('.');
    if pieces.next()!=Some("state"){return Err("Unknown V3 API");}
    let action=pieces.next().ok_or("Invalid V3 state action")?;
    let scope=pieces.next().ok_or("Invalid V3 state scope")?;
    let slot=name_value(args.first())?;
    let kind=if action=="get"{sig.result}else{*sig.types.get(1).ok_or("Missing state value")?};
    let prefix=match kind{Scalar::Real=>"real.",Scalar::Boolean if scope!="flag"=>"bool.",Scalar::String=>"text.",_=>""};
    let key:Rc<str>=format!("{prefix}{slot}").into();
    let table=match scope{
        "local"=>&mut cx.runtime.actors.get_mut(&cx.id).ok_or("Unknown V3 actor")?.variables,
        "global"|"static"=>&mut cx.runtime.game_properties.globals,
        "flag"=>&mut cx.runtime.game_properties.flags,
        _=>return Err("Invalid V3 state scope"),
    };
    if action=="get"{
        let value=table.get(&key).cloned().unwrap_or_else(||default_value(kind));
        if !value_type(kind,&value){return Err("Invalid V3 state type");}
        return Ok(Some(value));
    }
    let value=args.get(1).ok_or("Missing V3 state value")?;
    if action!="set"||!value_type(kind,value){return Err("Invalid V3 state write");}
    if !table.contains_key(&key)&&table.len()>=VARIABLE_LIMIT{return Err("Variable limit reached");}
    if scope=="flag"&&table.get(&key).is_some_and(|v|!v.zero())!=!value.zero(){cx.runtime.gates_dirty=true;}
    table.set_or_remove(key,(!value.zero()).then(||value.clone()));
    Ok(None)
}

type HostCallback<'a> = dyn FnMut(usize,Vec<Value>)->Result<Option<Value>,&'static str>+'a;

// The browser uses the browser's own WebAssembly implementation, not a wasm
// interpreter compiled to wasm. The callback has a strictly synchronous scope.
#[cfg(target_arch="wasm32")]
mod backend {
    use super::*;
    use wasm_bindgen::prelude::*;
    use wasm_encoder::{self as enc, reencode::{Reencode, Error}};
    use wasmparser::{Parser, Payload};

    // Insert an independent host-controlled instruction budget. Guest code
    // cannot address the appended global before this validated rewrite.
    fn meter(bytes:&[u8])->Result<Vec<u8>,String>{
        wasmparser::Validator::new().validate_all(bytes).map_err(|e|e.to_string())?;
        let mut globals=None;
        let mut exports=false;
        for payload in Parser::new(0).parse_all(bytes) {
            match payload.map_err(|e|e.to_string())? {
                Payload::GlobalSection(s)=>globals=Some(s.count()),
                Payload::ExportSection(_)=>exports=true,
                Payload::MemorySection(s)=>for memory in s {
                    let memory=memory.map_err(|e|e.to_string())?;
                    if memory.memory64||memory.shared||memory.initial>16||memory.maximum.is_none_or(|n|n>16){return Err("V3 guest memory limit".into());}
                },
                Payload::TableSection(s)=>for table in s{
                    let table=table.map_err(|e|e.to_string())?;
                    if table.ty.initial>4096||table.ty.maximum.is_none_or(|n|n>4096){return Err("V3 guest table limit".into());}
                },
                _=>{}
            }
        }
        let index=globals.ok_or("V3 global section required")?;
        if !exports{return Err("V3 export section required".into());}
        struct Meter(u32);
        impl Meter {
            fn charge(&self,f:&mut enc::Function){
                use enc::Instruction::*;
                for op in [GlobalGet(self.0),I32Const(1),I32Sub,GlobalSet(self.0),GlobalGet(self.0),I32Const(0),I32LtS,If(enc::BlockType::Empty),Unreachable,End]{f.instruction(&op);}
            }
        }
        impl Reencode for Meter{
            type Error=std::convert::Infallible;
            fn parse_global_section(&mut self,out:&mut enc::GlobalSection,section:wasmparser::GlobalSectionReader<'_>)->Result<(),Error<Self::Error>>{
                enc::reencode::utils::parse_global_section(self,out,section)?;
                out.global(enc::GlobalType{val_type:enc::ValType::I32,mutable:true,shared:false},&enc::ConstExpr::i32_const(100000));Ok(())
            }
            fn parse_export_section(&mut self,out:&mut enc::ExportSection,section:wasmparser::ExportSectionReader<'_>)->Result<(),Error<Self::Error>>{
                enc::reencode::utils::parse_export_section(self,out,section)?;
                out.export("__gw_browser_fuel",enc::ExportKind::Global,self.0);Ok(())
            }
            fn parse_function_body(&mut self,out:&mut enc::CodeSection,body:wasmparser::FunctionBody<'_>)->Result<(),Error<Self::Error>>{
                let mut f=self.new_function_with_parsed_locals(&body)?;
                self.charge(&mut f);
                let mut reader=body.get_operators_reader()?;
                while !reader.eof(){
                    let op=self.parse_instruction(&mut reader)?;
                    let loop_header=matches!(op,enc::Instruction::Loop(_));
                    f.instruction(&op);
                    if loop_header{self.charge(&mut f);}
                }
                out.function(&f);Ok(())
            }
        }
        let mut module=enc::Module::new();
        Meter(index).parse_core_module(&mut module,Parser::new(0),bytes).map_err(|e|e.to_string())?;
        Ok(module.finish())
    }

    #[wasm_bindgen(inline_js=r#"
export function v3Compile(bytes, entry, signatures) {
    const module = new WebAssembly.Module(bytes);
    const sigs = JSON.parse(signatures);
    const allowed = new Set(sigs.map(s => s.id));
    for (const i of WebAssembly.Module.imports(module)) {
        if (i.kind !== 'function' || !(i.module === 'gamewaffle' && allowed.has(i.name) || i.module === 'env' && i.name === 'abort'))
            throw new Error('Forbidden V3 import');
    }
    return {module, entry, sigs, instance:null, callback:null};
}
export function v3Run(code, pc, budget, callback) {
    code.callback = callback;
    try {
        if (!code.instance) {
            const functions = {};
            const read = ptr => {
                if (!ptr) return '';
                const memory=code.instance.exports.memory.buffer;
                if (ptr<4 || ptr%2 || ptr>=memory.byteLength) throw new Error('Invalid guest string');
                const size=new DataView(memory).getUint32(ptr-4,true);
                if (size%2||size>8192||ptr+size>memory.byteLength) throw new Error('Invalid guest string size');
                return String.fromCharCode(...new Uint16Array(memory,ptr,size/2));
            };
            const write = text => {
                const e=code.instance.exports, ptr=e.__new(text.length*2,2);
                const data=new Uint16Array(e.memory.buffer,ptr,text.length);
                for(let i=0;i<text.length;i++)data[i]=text.charCodeAt(i);
                return ptr;
            };
            for (let index=0;index<code.sigs.length;index++) {
                const s=code.sigs[index];
                functions[s.id]=(...args)=>{
                    const vals=args.map((a,i)=>s.types[i]==='integer'?a.toString():s.types[i]==='string'?read(a):s.types[i]==='boolean'?Boolean(a):a);
                    const result=JSON.parse(code.callback(index,JSON.stringify(vals)));
                    if(result.error)throw new Error(result.error);
                    const v=result.value;
                    return s.result==='integer'?BigInt(v):s.result==='string'?write(v):s.result==='boolean'?Number(v):v;
                };
            }
            code.instance=new WebAssembly.Instance(code.module,{gamewaffle:functions,env:{abort(){throw new Error('V3 guest trapped');}}});
        }
        const e=code.instance.exports;
        e.consumed.value=0;
        e.__gw_browser_fuel.value=100000+budget*1000;
        return new Int32Array([e[code.entry](pc,budget),e.consumed.value]);
    } catch(error) {
        code.instance=null;
        throw error;
    } finally {code.callback=null;}
}
"#)]
    extern "C" {
        #[wasm_bindgen(catch)]
        fn v3Compile(bytes:&[u8],entry:&str,signatures:&str)->Result<JsValue,JsValue>;
        #[wasm_bindgen(catch)]
        fn v3Run(code:&JsValue,pc:i32,budget:i32,callback:&JsValue)->Result<Vec<i32>,JsValue>;
    }
    pub(super) struct GuestCode {code:JsValue, signatures:Vec<Signature>}
    impl GuestCode {
        pub fn new(bytes:&[u8],entry:&str,sigs:&[Signature])->Result<Self,String>{
            let metered=meter(bytes)?;
            let code=v3Compile(&metered,entry,&serde_json::to_string(sigs).map_err(|e|e.to_string())?).map_err(|e|format!("V3 WASM: {e:?}"))?;
            Ok(Self{code,signatures:sigs.to_vec()})
        }
        pub fn run(&self,pc:i32,budget:i32,host:&mut HostCallback<'_>)->Result<(i32,i32),String>{
            // SAFETY: v3Run is synchronous, clears its callback in finally, and
            // cannot retain the closure. The borrowed host is valid until return.
            let ptr: *mut HostCallback<'static>=unsafe{std::mem::transmute::<*mut HostCallback<'_>,*mut HostCallback<'static>>(host as *mut _)};
            let signatures=self.signatures.clone();
            let callback=Closure::<dyn FnMut(u32,String)->String>::new(move |index:u32,raw:String|{
                let result=(|| {
                    let sig=signatures.get(index as usize).ok_or("Invalid V3 import index")?;
                    let values:Vec<serde_json::Value>=serde_json::from_str(&raw).map_err(|_|"Invalid V3 argument JSON")?;
                    if values.len()!=sig.types.len(){return Err("Invalid guest argument count");}
                    let args=values.into_iter().zip(&sig.types).map(|(v,t)|from_json(*t,v)).collect::<Result<Vec<_>,_>>()?;
                    let value=unsafe{(&mut *ptr)(index as usize,args)}?;
                    to_json(sig.result,value)
                })();
                match result{Ok(value)=>serde_json::json!({"value":value}).to_string(),Err(error)=>serde_json::json!({"error":error}).to_string()}
            });
            let values=v3Run(&self.code,pc,budget,callback.as_ref()).map_err(|e|format!("{e:?}"))?;
            match values.as_slice(){[next,used]=>Ok((*next,*used)),_=>Err("Invalid V3 result".into())}
        }
    }
    fn from_json(t:Scalar,v:serde_json::Value)->Result<Value,&'static str>{
        let value=match t{
            Scalar::Integer=>Value::Small(v.as_str().and_then(|v|v.parse().ok()).ok_or("Invalid integer")?),
            Scalar::Real=>Value::Real(v.as_f64().ok_or("Invalid real")?),
            Scalar::Boolean=>Value::Small(i64::from(v.as_bool().ok_or("Invalid boolean")?)),
            Scalar::String=>Value::Text(Rc::from(v.as_str().ok_or("Invalid string")?)),
            Scalar::Void=>return Err("Invalid argument"),
        };
        value_type(t,&value).then_some(value).ok_or("Invalid V3 value")
    }
    fn to_json(t:Scalar,v:Option<Value>)->Result<serde_json::Value,&'static str>{
        if t==Scalar::Void{return Ok(serde_json::Value::Null);}
        let v=v.ok_or("Missing V3 API result")?;
        if !value_type(t,&v){return Err("Wrong V3 API result type");}
        Ok(match (t,v){
            (Scalar::Integer,Value::Small(n))=>serde_json::json!(n.to_string()),
            (Scalar::Boolean,Value::Small(n))=>serde_json::json!(n!=0),
            (Scalar::Real,Value::Real(n))=>serde_json::json!(n),
            (Scalar::String,Value::Text(n))=>serde_json::json!(n.as_ref()),
            _=>unreachable!(),
        })
    }
}

#[cfg(all(not(target_arch="wasm32"),any(target_os="android",feature="portable-wasm",all(any(target_arch="x86_64",target_arch="aarch64"),any(target_os="linux",target_os="macos",target_os="windows")))))]
mod backend {
    use super::*;
    use std::cell::RefCell;
    #[cfg(any(target_os="android",feature="portable-wasm"))]
    use wasmi as engine_api;
    #[cfg(not(any(target_os="android",feature="portable-wasm")))]
    use wasmtime as engine_api;
    use engine_api::{Caller,Config,Engine,Extern,FuncType,Global,Linker,Module,Store,StoreLimits,StoreLimitsBuilder,TypedFunc,Val};
    #[cfg(any(target_os="android",feature="portable-wasm"))]
    use wasmi::core::ValType;
    #[cfg(not(any(target_os="android",feature="portable-wasm")))]
    use wasmtime::ValType;
    type EngineResult<T> = Result<T,engine_api::Error>;
    fn error(message:impl Into<String>)->engine_api::Error{
        #[cfg(any(target_os="android",feature="portable-wasm"))]
        {engine_api::Error::new(message.into())}
        #[cfg(not(any(target_os="android",feature="portable-wasm")))]
        {engine_api::Error::msg(message.into())}
    }
    struct HostSlot { callback:Option<*mut HostCallback<'static>>,limits:StoreLimits }
    struct Instance {store:Store<HostSlot>,run:TypedFunc<(i32,i32),i32>,consumed:Global}
    pub(super) struct GuestCode {instance:RefCell<Instance>}
    fn engine()->Result<&'static Engine,String>{
        static ENGINE:std::sync::OnceLock<Result<Engine,String>>=std::sync::OnceLock::new();
        ENGINE.get_or_init(|| {
            let mut config=Config::default();config.consume_fuel(true);
            #[cfg(any(target_os="android",feature="portable-wasm"))]
            {Ok(Engine::new(&config))}
            #[cfg(not(any(target_os="android",feature="portable-wasm")))]
            {Engine::new(&config).map_err(|e|e.to_string())}
        }).as_ref().map_err(Clone::clone)
    }
    fn val_type(t:Scalar)->ValType {match t{Scalar::Integer=>ValType::I64,Scalar::Real=>ValType::F64,_=>ValType::I32}}
    fn string_from(caller:&mut Caller<'_,HostSlot>,ptr:i32)->EngineResult<Value>{
        if ptr==0{return Ok(Value::Text(Rc::from("")));}
        let offset=usize::try_from(ptr).map_err(|_|error("Invalid guest string pointer"))?;
        let Some(Extern::Memory(memory))=caller.get_export("memory") else{return Err(error("Missing guest memory"));};
        let bytes=memory.data(&*caller);
        let len=bytes.get(offset.checked_sub(4).ok_or_else(||error("Invalid pointer"))?..offset)
            .map(|a|u32::from_le_bytes(a.try_into().unwrap()) as usize).ok_or_else(||error("Invalid pointer"))?;
        if len>8192||len%2!=0{return Err(error("Invalid guest string size"));}
        let data=bytes.get(offset..offset.checked_add(len).ok_or_else(||error("Invalid string range"))?).ok_or_else(||error("Invalid string range"))?;
        let words=data.chunks_exact(2).map(|v|u16::from_le_bytes([v[0],v[1]])).collect::<Vec<_>>();
        let text=String::from_utf16(&words).map_err(|_|error("Invalid guest UTF-16"))?;
        Ok(Value::Text(Rc::from(text)))
    }
    #[cfg(any(target_os="android",feature="portable-wasm"))]
    fn real_from_val(n:wasmi::core::F64)->f64{f64::from_bits(n.to_bits())}
    #[cfg(not(any(target_os="android",feature="portable-wasm")))]
    fn real_from_val(n:u64)->f64{f64::from_bits(n)}
    #[cfg(any(target_os="android",feature="portable-wasm"))]
    fn real_to_val(n:f64)->Val{Val::F64(wasmi::core::F64::from_bits(n.to_bits()))}
    #[cfg(not(any(target_os="android",feature="portable-wasm")))]
    fn real_to_val(n:f64)->Val{Val::F64(n.to_bits())}
    fn decode(caller:&mut Caller<'_,HostSlot>,t:Scalar,v:&Val)->EngineResult<Value>{
        let value=match (t,v){
            (Scalar::Integer,Val::I64(n))=>Value::Small(*n),
            (Scalar::Real,Val::F64(n))=>Value::Real(real_from_val(*n)),
            (Scalar::Boolean,Val::I32(n))=>Value::Small(i64::from(*n!=0)),
            (Scalar::String,Val::I32(ptr))=>string_from(caller,*ptr)?,
            _=>return Err(error("Invalid V3 import value")),
        };
        if !value_type(t,&value){return Err(error("Invalid V3 value"));}
        Ok(value)
    }
    fn encode(caller:&mut Caller<'_,HostSlot>,t:Scalar,value:Value)->EngineResult<Val>{
        if !value_type(t,&value){return Err(error("Wrong V3 API result type"));}
        Ok(match (t,value){
            (Scalar::Integer,Value::Small(n))=>Val::I64(n),
            (Scalar::Boolean,Value::Small(n))=>Val::I32(n as i32),
            (Scalar::Real,Value::Real(n))=>real_to_val(n),
            (Scalar::String,Value::Text(s))=>{
                let data=s.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<_>>();
                let Some(Extern::Func(new))=caller.get_export("__new") else {return Err(error("Missing guest allocator"));};
                let ptr=new.typed::<(i32,i32),i32>(&*caller)?.call(&mut *caller,(data.len() as i32,2))?;
                let Some(Extern::Memory(memory))=caller.get_export("memory") else{return Err(error("Missing guest memory"));};
                memory.write(&mut *caller,ptr as usize,&data)?;
                Val::I32(ptr)
            }
            _=>unreachable!(),
        })
    }
    impl GuestCode {
        pub fn new(bytes:&[u8],entry:&str,sigs:&[Signature])->Result<Self,String>{
            let create=|| -> EngineResult<Self>{
                let engine=engine().map_err(error)?;
                let module=Module::new(engine,bytes)?;
                // Do not expose WASI, filesystem, clock, or ambient authority.
                let mut linker=Linker::new(engine);
                for (index,sig) in sigs.iter().cloned().enumerate(){
                    let params=sig.types.iter().copied().map(val_type);
                    let results=if sig.result==Scalar::Void{vec![]}else{vec![val_type(sig.result)]};
                    #[cfg(any(target_os="android",feature="portable-wasm"))]
                    let ty=FuncType::new(params,results);
                    #[cfg(not(any(target_os="android",feature="portable-wasm")))]
                    let ty=FuncType::new(engine,params,results);
                    let id=sig.id.clone();
                    linker.func_new("gamewaffle",&id,ty,move |mut caller:Caller<'_,HostSlot>,args,results|{
                        let values=args.iter().zip(&sig.types).map(|(v,t)|decode(&mut caller,*t,v)).collect::<EngineResult<Vec<_>>>()?;
                        let callback=caller.data().callback.ok_or_else(||error("No active engine call"))?;
                        // SAFETY: installed only for the synchronous call below;
                        // it is cleared before the borrowed host goes out of scope.
                        let value=unsafe{(&mut *callback)(index,values)}.map_err(error)?;
                        if sig.result!=Scalar::Void{results[0]=encode(&mut caller,sig.result,value.ok_or_else(||error("Missing API result"))?)?;}
                        Ok(())
                    })?;
                }
                linker.func_wrap("env","abort",|_:i32,_:i32,_:i32,_:i32|->EngineResult<()>{Err(error("V3 guest trapped"))})?;
                let mut store=Store::new(engine,HostSlot{callback:None,limits:StoreLimitsBuilder::new().memory_size(1024*1024).table_elements(4096).instances(1).build()});
                store.limiter(|s|&mut s.limits);store.set_fuel(1_000_000)?;
                let instance=linker.instantiate(&mut store,&module)?;
                #[cfg(any(target_os="android",feature="portable-wasm"))]
                let instance=instance.start(&mut store)?;
                let run=instance.get_typed_func::<(i32,i32),i32>(&mut store,entry)?;
                let consumed=instance.get_global(&mut store,"consumed").ok_or_else(||error("Missing budget counter"))?;
                Ok(Self{instance:RefCell::new(Instance{store,run,consumed})})
            };
            create().map_err(|e|e.to_string())
        }
        pub fn run(&self,pc:i32,budget:i32,host:&mut HostCallback<'_>)->Result<(i32,i32),String>{
            let mut instance=self.instance.try_borrow_mut().map_err(|_|"Reentrant V3 guest")?;
            let Instance{store,run,consumed}= &mut *instance;
            store.set_fuel(100_000+budget as u64*1000).map_err(|e|e.to_string())?;
            consumed.set(&mut *store,Val::I32(0)).map_err(|e|e.to_string())?;
            // SAFETY: the Wasmtime call is synchronous and all imported
            // functions are under our control. Always clear callback on return.
            let ptr=unsafe{std::mem::transmute::<*mut HostCallback<'_>,*mut HostCallback<'static>>(host as *mut _)};
            store.data_mut().callback=Some(ptr);
            let result=run.call(&mut *store,(pc,budget));
            store.data_mut().callback=None;
            let next=result.map_err(|e|e.to_string())?;
            let used=consumed.get(&mut *store).i32().ok_or("Invalid budget counter")?;
            Ok((next,used))
        }
    }
}

#[cfg(not(any(target_arch="wasm32",target_os="android",feature="portable-wasm",all(any(target_arch="x86_64",target_arch="aarch64"),any(target_os="linux",target_os="macos",target_os="windows")))))]
mod backend {
    use super::*;
    pub(super) struct GuestCode;
    impl GuestCode {
        pub fn new(_: &[u8],_: &str,_: &[Signature])->Result<Self,String>{Err("V3 cartridges are not supported by this player".into())}
        pub fn run(&self,_:i32,_:i32,_:&mut HostCallback<'_>)->Result<(i32,i32),String>{Err("V3 unavailable".into())}
    }
}
