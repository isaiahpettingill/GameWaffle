// Identical lowering and AssemblyScript backend as the native compiler.
import {compileV3} from '../src/v3/compiler.mjs';
import {parseV3,formatV3,scriptConfig} from '../src/v3/source.mjs';
import {encodeCbor} from '../src/cartridge.mjs';
export function parseSourceJob({source,moduleName,metadata}){
  return parseV3(source,{moduleName,metadata:metadata??undefined});
}
export async function compileJob(job){
  if(job.kind==='parse')return encodeCbor(parseSourceJob(job));
  if(job.kind==='parse-batch'){
    const parsed=Object.create(null);
    for(const [key,source] of Object.entries(job.jobs)){
      try{parsed[key]=parseSourceJob(source);}catch{/* Report invalid files individually when requested. */}
    }
    return encodeCbor(parsed);
  }
  const {unit,modules,registry,owner,event}=job;
  for(const [moduleName,script] of [['',unit],...Object.entries(modules??{})]){
    if(script.sourcePath?.endsWith('.as')&&script.v3Source){
      const parsed=parseV3(script.v3Source,{moduleName,original:script});
      if(formatV3(parsed,moduleName)!==formatV3(script,moduleName)||JSON.stringify(scriptConfig(parsed,moduleName))!==JSON.stringify(scriptConfig(script,moduleName)))throw Error('AssemblyScript source and block cache differ: '+script.sourcePath);
    }
  }
  const artifact=await compileV3(unit,{modules,owner,registry,engineBridge:true,eventFilter:event});
  const entry=artifact.manifest.events[event];
  if(!entry)throw Error('No executable V3 blocks for '+event);
  return encodeCbor({wasm:artifact.wasm,entry:entry.entry,states:entry.states,export:entry.export,debug:entry.debug,imports:artifact.manifest.imports});
}

export {upgradeProjectFiles,migrateArchive} from '../src/v3/migrate.mjs';
