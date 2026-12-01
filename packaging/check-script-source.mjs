import assert from 'node:assert/strict';
import {readFile,mkdtemp,rm,writeFile} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {zipSync} from 'fflate';
import {compileProject} from '../src/compiler.mjs';
import {pack} from '../src/pack.mjs';
import {initialGameScript} from '../src/game-script.mjs';
import {initialRoomScript} from '../src/room-script.mjs';
import {initialTileScript} from '../src/tile-script.mjs';
import {decodeScriptSource,encodeScriptSource,readScriptFile} from '../src/script-source.mjs';

const fixture='demo';
const read=(path,encoding)=>readFile(join(fixture,path),encoding);
const project=JSON.parse(await read('project.json','utf8'));
const scripts=new Map();
const source=async path=>(await readScriptFile(read,path)).unit;
scripts.set('game',initialGameScript(project));
scripts.set('room:'+project.start,initialRoomScript(project.rooms[project.start]));
const tileId=Object.keys(project.tiles)[0];
scripts.set('tile:'+tileId,initialTileScript(project.tiles[tileId]));
for(const [id,sprite] of Object.entries(project.sprites))if(sprite.script)scripts.set(id,await source(sprite.script));

function prepare(extension,explicit=true){
  const manifest=structuredClone(project), files={};
  for(const [id,unit] of scripts){
    let path;
    if(id==='game'){
      path='scripts/game.'+extension;
      if(explicit)manifest.gameScript=path;
    }else if(id.startsWith('room:')){
      path=`scripts/rooms/${id.slice(5)}.${extension}`;
      if(explicit)manifest.rooms[id.slice(5)].script=path;
    }else if(id.startsWith('tile:')){
      path=`scripts/tiles/${id.slice(5)}.${extension}`;
      if(explicit)manifest.tiles[id.slice(5)].script=path;
    }else{
      path=`scripts/sprites/${id}.${extension}`;
      manifest.sprites[id].script=path;
    }
    const editable={...unit,layout:{tick:[32,64]}};
    const data=encodeScriptSource(path,editable);
    files[path]=Buffer.from(extension==='json5'?'// Structured block source\n'+data:data);
    assert.deepEqual(decodeScriptSource(path,files[path]).layout,editable.layout);
  }
  files['project.json']=Buffer.from(JSON.stringify(manifest));
  return files;
}
const fromFiles=files=>compileProject(fixture,{store:{read:async(path,encoding)=>Object.hasOwn(files,path)
  ? encoding?files[path].toString(encoding):files[path] : read(path,encoding)}});
const binary=pack(await fromFiles(prepare('cbor',false)));
assert.deepEqual(pack(await fromFiles(prepare('ws',false))),binary,'WaffleScript produces the same cartridge');
const structured=prepare('json5');
assert.deepEqual(pack(await fromFiles(structured)),binary,'JSON5 produces the same cartridge');
assert.throws(()=>decodeScriptSource('bad.json5','{events:'),/bad\.json5:/);
assert.throws(()=>decodeScriptSource('bad.ws','on tick\n  jump(\nend'),/bad\.ws:2:/);

const directory=await mkdtemp(join(tmpdir(),'gw-source-'));
try{
  // Archive only needs the JSON5 scripts and assets referenced by this fixture.
  const assets=await (await import('../src/project-store.mjs')).projectStore(fixture);
  for(const path of [...await assets.list('assets'),...await assets.list('scripts/modules')])structured[path]=await read(path);
  const archive=join(directory,'text.waffleproj');
  await writeFile(archive,zipSync(structured));
  assert.deepEqual(pack(await compileProject(archive)),binary,'Archived JSON5 produces the same cartridge');
}finally{await rm(directory,{recursive:true,force:true});}
console.log('Passed cartridge parity for WaffleScript, JSON5, and legacy CBOR across all script surfaces');
