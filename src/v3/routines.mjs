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

