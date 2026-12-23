// Identical lowering and AssemblyScript backend as the native compiler.
import {compileV3} from '../src/v3/compiler.mjs';
import {encodeCbor} from '../src/cartridge.mjs';
export async function compileJob({unit,modules,registry,owner,event}){
  const artifact=await compileV3(unit,{modules,owner,registry,engineBridge:true,eventFilter:event});
  const entry=artifact.manifest.events[event];
  if(!entry)throw Error('No executable V3 blocks for '+event);
  return encodeCbor({wasm:artifact.wasm,entry:entry.entry,states:entry.states,export:entry.export,debug:entry.debug,imports:artifact.manifest.imports});
}
