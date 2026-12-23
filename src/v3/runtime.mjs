import {zero} from './api.mjs';

const MAX_TICK=Number.MAX_SAFE_INTEGER;
const scalarValue=(type,value)=>{
  if(type==='integer'){
    if(typeof value==='number'&&Number.isSafeInteger(value))value=BigInt(value);
    if(typeof value==='string'&&/^-?\d{1,20}$/.test(value))value=BigInt(value);
    if(typeof value!=='bigint'||BigInt.asIntN(64,value)!==value)throw Error('Expected signed 64-bit integer');
  }else if(type==='real'){
    if(typeof value!=='number'||!Number.isFinite(value))throw Error('Expected finite real');
  }else if(type==='boolean'){
    if(typeof value!=='boolean')throw Error('Expected boolean');
  }else if(type==='string'){
    if(typeof value!=='string'||value.length>4096)throw Error('Expected string up to 4096 code units');
  }else throw Error('Unknown scalar type');
  return value;
};
const checkedTick=value=>{
  if(!Number.isSafeInteger(value)||value<0)throw Error('Invalid simulation tick');
  return value;
};
const slotKey=(scope,actor,owner,name,type)=>JSON.stringify([scope,scope==='local'?actor:scope==='frame'?owner:0,name,type]);
const get=(map,key,type)=>map.has(key)?map.get(key):zero(type);
const saveMap=map=>[...map].sort(([a],[b])=>a<b?-1:a>b?1:0).map(([key,value])=>[key,typeof value==='bigint'?value.toString():value]);
function loadMap(entries,allowed){
  if(!Array.isArray(entries)||entries.length>4096)throw Error('Invalid state slots');
  const map=new Map();
  for(const [key,value] of entries){
    const parsed=JSON.parse(key),type=parsed.at(-1);
    if(!allowed.includes(parsed[0])||JSON.stringify(parsed)!==key||map.has(key)||key.length>512)throw Error('Invalid state key');
    map.set(key,scalarValue(type,value));
  }
  return map;
}

// One scheduler owns all global/local/module state, never a WebAssembly heap.
// The host is the sole engine capability: invoke(name, args, actor, event).
export class V3Runtime {
  constructor(host){
    if(typeof host?.invoke!=='function')throw Error('An engine capability adapter is required');
    this.host=host;this.state=new Map();this.frames=new Map();this.programs=new Map();this.tick=0;
  }
  register(id,artifact){
    const {manifest,wasm}=artifact;
    if(typeof id!=='string'||!id||this.programs.has(id)||manifest.version!==3)throw Error('Invalid V3 program');
    const module=new WebAssembly.Module(wasm);
    const signatures=new Map(manifest.imports.map(i=>[i.id,i]));
    for(const imp of WebAssembly.Module.imports(module)){
      if(imp.kind!=='function'||!(imp.module==='gamewaffle'&&signatures.has(imp.name)||imp.module==='env'&&imp.name==='abort'))throw Error('Forbidden WASM import: '+imp.module+'.'+imp.name);
    }
    // Bind state restoration to both the binary and the capability manifest.
    const identity=Array.from(wasm,b=>b.toString(16).padStart(2,'0')).join('')+JSON.stringify(manifest);
    this.programs.set(id,{module,manifest,identity});
  }
  start(program,actor,event){
    const p=this.programs.get(program),entry=p?.manifest.events[event];
    if(!entry||entry.entry===-1)return false;
    if(!Number.isSafeInteger(actor)||actor<0)throw Error('Invalid actor');
    const id=JSON.stringify([program,actor,event]);
    if(this.frames.has(id))return false;
    if(this.frames.size>=4096)throw Error('Too many suspended events');
    this.frames.set(id,{program,actor,event,pc:entry.entry,wake:this.tick,slots:new Map()});
    return true;
  }
  resume(tick,budget=1024){
    checkedTick(tick);
    if(tick<this.tick||!Number.isInteger(budget)||budget<1||budget>65536)throw Error('Invalid script budget or tick');
    this.tick=tick;
    // A full frame remains resumable after a cooperative budget yield.
    for(const [id,frame] of [...this.frames]){
      if(budget<=0)break;
      if(frame.wake>tick)continue;
      const program=this.programs.get(frame.program),entry=program.manifest.events[frame.event];
      let instance;
      const readString=ptr=>{
        if(!ptr)return '';
        const memory=instance.exports.memory.buffer;
        if(ptr<4||ptr%2||ptr>=memory.byteLength)throw Error('Invalid guest string');
        const size=new DataView(memory).getUint32(ptr-4,true);
        if(size%2||size>8192||ptr+size>memory.byteLength)throw Error('Invalid guest string size');
        return String.fromCharCode(...new Uint16Array(memory,ptr,size/2));
      };
      const writeString=value=>{
        const ptr=instance.exports.__new(value.length*2,2);
        const data=new Uint16Array(instance.exports.memory.buffer,ptr,value.length);
        for(let i=0;i<value.length;i++)data[i]=value.charCodeAt(i);
        return ptr;
      };
      const decode=(type,v)=>scalarValue(type,type==='string'?readString(v):type==='boolean'?Boolean(v):v);
      const encode=(type,v)=>{if(type==='void')return;v=scalarValue(type,v);return type==='string'?writeString(v):type==='boolean'?Number(v):v;};
      const invoke=(sig,raw)=>{
        const args=raw.map((v,i)=>decode(sig.types[i],v));
        const [name,value]=args;
        const match=sig.name.match(/^state\.(get|set)\.(local|global|static|flag)$/);
        if(match){
          const type=match[1]==='get'?sig.result:sig.types[1];
          const key=slotKey(match[2],frame.actor,id,name,type);
          if(match[1]==='get')return encode(type,get(this.state,key,type));
          if(!this.state.has(key)&&this.state.size>=4096)throw Error('State slot limit exceeded');
          this.state.set(key,value);return;
        }
        if(sig.name==='frame.get'||sig.name==='frame.set'){
          const type=sig.name==='frame.get'?sig.result:sig.types[1];
          const key=slotKey('frame',0,id,name,type);
          if(sig.name==='frame.get')return encode(type,get(frame.slots,key,type));
          frame.slots.set(key,value);return;
        }
        if(sig.name==='sleep'){
          frame.wake=Math.min(MAX_TICK,tick+Number(name<1n?1n:name>4294967295n?4294967295n:name));return;
        }
        if(sig.name==='math.divide'||sig.name==='math.integer_divide'){
          if(sig.name==='math.integer_divide'&&value===0n)throw Error('Integer division by zero');
          const v=typeof name==='bigint'?(value===0n?0n:BigInt.asIntN(64,name/value)):(value===0?0:name/value);
          return encode(sig.result,v);
        }
        return encode(sig.result,this.host.invoke(sig.name,args,frame.actor,frame.event));
      };
      const imports=Object.fromEntries(program.manifest.imports.map(sig=>[sig.id,(...args)=>invoke(sig,args)]));
      instance=new WebAssembly.Instance(program.module,{gamewaffle:imports,env:{abort(){throw Error('AssemblyScript trapped');}}});
      try{
        frame.pc=instance.exports[entry.export](frame.pc,Math.min(1024,budget));
        budget-=instance.exports.consumed.value;
        this.frames.delete(id);
        if(frame.pc!==-1)this.frames.set(id,frame);
      }catch(error){
        // Never retry partially executed commands after a trap.
        this.frames.delete(id);throw error;
      }
    }
  }
  removeActor(actor){
    for(const [id,frame] of this.frames)if(frame.actor===actor)this.frames.delete(id);
    for(const key of this.state.keys()){const [scope,id]=JSON.parse(key);if(scope==='local'&&id===actor)this.state.delete(key);}
  }
  save(){
    return {version:3,tick:this.tick,programs:[...this.programs].map(([id,p])=>[id,p.identity]),
      state:saveMap(this.state),frames:[...this.frames].map(([id,f])=>[id,{...f,slots:saveMap(f.slots)}])};
  }
  restore(snapshot){
    if(snapshot.version!==3)throw Error('Unsupported V3 save');
    const tick=checkedTick(snapshot.tick);
    if(JSON.stringify(snapshot.programs)!==JSON.stringify([...this.programs].map(([id,p])=>[id,p.identity])))throw Error('V3 save belongs to different scripts');
    const state=loadMap(snapshot.state,['local','global','static','flag']),frames=new Map();
    if(!Array.isArray(snapshot.frames)||snapshot.frames.length>4096)throw Error('Invalid continuation list');
    for(const [id,f] of snapshot.frames){
      if(id!==JSON.stringify([f.program,f.actor,f.event])||!this.programs.get(f.program)?.manifest.events[f.event]||!Number.isSafeInteger(f.actor)||f.actor<0||!Number.isInteger(f.pc)||f.pc<0||f.pc>=this.programs.get(f.program).manifest.events[f.event].states||frames.has(id))throw Error('Invalid continuation');
      checkedTick(f.wake);frames.set(id,{...f,slots:loadMap(f.slots,['frame'])});
    }
    this.tick=tick;this.state=state;this.frames=frames;
  }
}
