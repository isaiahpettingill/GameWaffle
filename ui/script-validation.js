import {lowerV3} from '../src/v3/compiler.mjs';
import {propertyAliases,validateCollections,moduleClass,withModuleClasses} from '../src/collections.mjs';
import {compileScript} from '../src/script.mjs';
import {parseScript,locations} from '../src/wafflescript.mjs';
import {resourceTables} from '../src/resource-tables.mjs';
export async function validateText(source,moduleName,registry,base){return validateUnit(parseScript(source),moduleName,registry,source,base);}
export async function validateUnit(unit,moduleName,registry,source='',base=globalThis.location.href){
  if(moduleName && Object.keys(unit.events).length){
    const from=source.search(/^\s*on\s/m);
    throw Object.assign(Error('Modules can contain procedures and functions only'),{from:Math.max(0,from)});
  }
  let modules={};
  if(unit.imports.length){
    const res=await fetch(new URL('./api/modules',base),{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({imports:unit.imports,moduleName})});
    modules=await res.json();if(!res.ok)throw Error(modules.error);
  }
  try{
    let references=registry;
    if(registry?.gameScript){
      const {locale,tables}=resourceTables(registry.localization,unit.declarations?.resources);
      references={...registry,collections:validateCollections(withModuleClasses(unit.collections,registry.moduleTypes)),
        propertyAliases:propertyAliases(unit.declarations?.globals,unit.declarations?.flags,registry.items),
        controls:{...registry.controls,...unit.declarations?.controls},menus:{...registry.menus,...unit.declarations?.menus},
        events:{...registry.events,...unit.declarations?.events},flags:{...registry.flags,...unit.declarations?.flags},text:tables[locale]??{}};
    }
    if(moduleName&&unit.collections){
      if(!registry?.v3)throw Error('Use V3 module classes');
      const fields=moduleClass(moduleName,unit),types={...registry.collections.types};
      delete types[moduleName];if(fields)types[moduleName]=fields;
      const inventories={...registry.collections.inventories};
      if(fields)inventories[moduleName]=[moduleName];else delete inventories[moduleName];
      references={...registry,collections:validateCollections({...registry.collections,types,inventories})};
    }
    const scope=moduleName?{...references,moduleScript:true,staticOwner:'module:'+moduleName}:references;
    compileScript(unit,modules,undefined,scope);
    if(scope?.v3)lowerV3(unit,{modules,registry:scope,owner:scope.staticOwner,engineBridge:true});
  }catch(err){Object.assign(err,locations.get(err.node));throw err;}
  return unit;
}
