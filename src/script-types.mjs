const id=value=>typeof value==='string'&&/^[A-Za-z_][A-Za-z_0-9]{0,63}$/.test(value)&&value!=='__proto__';
const payloadTypes=new Set(['integer','real','boolean']);

export function scriptTypes(source={}){
  if(!source||typeof source!=='object'||Array.isArray(source)||Object.keys(source).length>32)
    throw Error('Use up to 32 enum and bitflags declarations');
  return new Map(Object.entries(source).map(([name,definition])=>{
    const {kind,members} = definition??{};
    const flags=kind==='bitflags';
    if(!id(name)||(!flags&&kind!=='enum')||!members||typeof members!=='object'||Array.isArray(members))
      throw Error('Invalid enum or bitflags declaration: '+name);
    const entries=Object.entries(members);
    if(!entries.length||entries.length>(flags?53:64))throw Error(`${name}: choose 1–${flags?53:64} members`);
    const variants=new Map(entries.map(([member,fields],tag)=>{
      if(!id(member)||!Array.isArray(fields)||fields.length>(flags?0:8)||fields.some(field=>!payloadTypes.has(field)))
        throw Error(`${name}::${member}: use up to eight integer, real, or boolean fields in enum variants`);
      return [member,{tag,fields}];
    }));
    return [name,{kind,variants,width:1+Math.max(...entries.map(([,fields])=>fields.length))}];
  }));
}

export function scriptType(unit,cache,variant){
  if(!Array.isArray(variant?.variant)||variant.variant.length!==2||!Array.isArray(variant.args))throw Error('Invalid type member');
  const [name,member]=variant.variant;
  if(!cache.has(unit))cache.set(unit,scriptTypes(unit.types));
  const type=cache.get(unit).get(name),entry=type?.variants.get(member);
  if(!entry)throw Error(`Unknown type member ${name}::${member}`);
  return {type,entry,name,member};
}
