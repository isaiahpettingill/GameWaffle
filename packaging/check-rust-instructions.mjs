import assert from 'node:assert/strict';
import { readFileSync, writeFileSync } from 'node:fs';
import { Blocks, Opcodes, actorReadings, entityQueries, reporters, buttons, messageInputs } from '../src/schema.mjs';
import { operations } from '../src/script.mjs';
import { shaderNodes, shaderTemplates, starterShader } from '../src/shader-graph.mjs';
import { shaderPresets } from '../src/shader-presets.mjs';

const blocks=Object.fromEntries(Object.entries(Blocks).map(([name,[,fields]])=>[
  name,{
    opcode:Opcodes[name]??null,
    fields:fields.map(([name,kind,fallback,optional])=>({name,kind,fallback:fallback??null,optional:optional==='optional'})),
  },
]));
const metadata={
  actorReadings:Object.entries(actorReadings),
  entityQueries:Object.entries(entityQueries).map(([name,[,result,params]])=>[name,result,params.map(([kind])=>kind)]),
  reporters:Object.entries(reporters).map(([name,[,,result,params]])=>[name,result,params.map(([kind])=>kind)]),
  buttons,messageInputs,operations,
};
const path=new URL('../compiler/src/instructions.json',import.meta.url);
const lines=Object.entries(blocks).map(([name,value])=>'    '+JSON.stringify(name)+': '+JSON.stringify(value));
const output='{"blocks": {\n'+lines.join(',\n')+'\n  },\n  '+JSON.stringify(metadata).slice(1)+'\n';
if(process.argv.includes('--write'))writeFileSync(path,output);
else assert.equal(readFileSync(path,'utf8'),output,'Update Rust instruction data with node packaging/check-rust-instructions.mjs --write');

for(const [file, expected] of Object.entries({
  'shader-nodes':Object.fromEntries(Object.entries(shaderNodes).map(([name,spec])=>[name,{
    ...spec,emit:spec.emit?.(Array.from({length:spec.ports.length},(_,index)=>'$'+index+'$')),
  }])),
  'shader-templates':Object.fromEntries(Object.keys(shaderTemplates).map(name=>[name,starterShader(name)])),
  'shader-presets':shaderPresets,
})){
  const data=new URL('../compiler/data/'+file+'.json',import.meta.url);
  const output=JSON.stringify(expected,null,file==='shader-templates'?undefined:2)+'\n';
  if(process.argv.includes('--write'))writeFileSync(data,output);
  else assert.deepEqual(JSON.parse(readFileSync(data,'utf8')),JSON.parse(output),
    'Update Rust shader data with node packaging/check-rust-instructions.mjs --write');
}
