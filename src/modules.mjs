import {readScriptFile} from './script-source.mjs';
import {variableName} from './script.mjs';

export async function loadModules(script,read,modules=Object.create(null),visiting=new Set()){
  for(const name of script.imports??[]){
    if(!variableName(name)||visiting.has(name))throw Error('Invalid or circular import '+name);
    if(Object.hasOwn(modules,name))continue;
    const {path,unit}=await readScriptFile(read,'scripts/modules/'+name+'.as','scripts/modules/'+name+'.ws');
    if(!unit)throw Error('Cannot read module '+name);
    if(Object.keys(unit.events).length)throw Error('Move event handlers out of '+path);
    if(Object.keys(unit.declarations?.resources??{}).length)throw Error('Declare text resources in the Game script: '+path);
    visiting.add(name);await loadModules(unit,read,modules,visiting);visiting.delete(name);
    modules[name]=unit;
  }
  return modules;
}
