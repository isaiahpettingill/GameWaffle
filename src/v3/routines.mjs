// A module cannot import itself; recursion can occur within its routine graph.
export function recursiveRoutines(unit){
 const routines=unit.routines??{}, edges=new Map();
 function visit(v,found){if(!v||typeof v!=='object')return;
   const name=v.call??(v.op==='call'?v.name:null);
   if(name&&Object.hasOwn(routines,name))found.add(name);
   for(const child of Object.values(v))visit(child,found);
 }
 for(const [name,r] of Object.entries(routines)){const found=new Set();visit(r,found);edges.set(name,found);}
 return [...edges.keys()].filter(start=>{
   const seen=new Set();function walk(name){if(seen.has(name))return false;seen.add(name);for(const next of edges.get(name)??[])if(next===start||walk(next))return true;return false;}
   return walk(start);
 });
}


export function validateV3Routines(unit){
 const recursive=recursiveRoutines(unit);
 if(recursive.length)throw Error('Recursion is not supported: '+recursive.join(', '));
 for(const [name,r] of Object.entries(unit.routines??{})){
   if(r.returnType&&r.body)throw Error('Value function '+name+' must be a single-expression arrow');
 }
}
// Upgrade the brief V3 transitional representation. Never discard a body.
export function normalizeV3Routines(unit){
 const routines=Object.fromEntries(Object.entries(unit.routines??{}).map(([name,r])=>{
   if(!r.returnType||!r.body)return [name,r];
   if(r.body.length!==1||r.body[0].op!=='return'||!Object.hasOwn(r.body[0],'value'))throw Error('Rewrite '+name+' as a single-expression arrow or void procedure');
   const {body,...signature}=r;return [name,{...signature,result:body[0].value}];
 }));
 const result={...unit,routines};validateV3Routines(result);return result;
}
