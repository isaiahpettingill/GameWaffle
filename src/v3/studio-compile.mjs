// Native Studio invokes this helper without a shell. Only guest artifacts
// are returned; the Rust compiler retains cartridge signing and media.
import {compileProject} from '../compiler.mjs';
import {encodeCbor} from '../cartridge.mjs';
import {writeFile} from 'node:fs/promises';
const [project,output]=process.argv.slice(2);
if(!project||!output)throw Error('Usage: studio-compile project.waffleproj output.cbor');
const cart=await compileProject(project);
if(cart.runtimeAbi!==48)throw Error('Expected a V3 project');
const artifacts=Object.fromEntries(Object.entries(cart.sprites).map(([id,sprite])=>[
  id,Object.fromEntries(Object.entries(sprite.program??{}).map(([event,program])=>{
    if(!program.v3)throw Error('Missing WASM guest: '+id+'/'+event);
    return [event,program.v3];
  }))
]));
await writeFile(output,encodeCbor(artifacts));
