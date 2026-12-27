import {access} from 'node:fs/promises';
import {spawnSync} from 'node:child_process';
import {resolve} from 'node:path';

function run(command,args){
  const result=spawnSync(command,args,{stdio:'inherit'});
  if(result.error)throw result.error;
  if(result.status!==0)process.exit(result.status??1);
}
const options=process.argv.slice(2);
const browser=options[0]==='--browser';
const rebuild=options.includes('--rebuild');
const args=(browser?options.slice(1):options).filter(arg=>arg!=='--rebuild');
const target=resolve(process.env.CARGO_TARGET_DIR||'studio/target');
const studio=resolve(target,'debug','gamewaffle-studio'+(process.platform==='win32'?'.exe':''));
const available=async file=>{try{await access(file);return true;}catch{return false;}};
const assets=['site/projects.html','site/starter-projects.json','site/index.html'];
if(browser)assets.push('runtime/runtime_bg.wasm','runtime/runtime.js','asset-codec/asset-codec_bg.wasm','asset-codec/asset-codec.cjs');
const buildAssets=rebuild||!(await Promise.all(assets.map(file=>available('web-built/'+file)))).every(Boolean);

// Opening an existing Studio build should never wait on package installation or Cargo.
if(browser||buildAssets)await import('./check-dependencies.mjs');
if(buildAssets)run(process.execPath,['src/build.mjs']);
if(browser){
  run(process.execPath,['src/server.mjs','--open',...args]);
}else{
  if(rebuild||!await available(studio)){
    run('cargo',['build','--locked','--manifest-path','studio/Cargo.toml','--target-dir',target]);
  }
  run(studio,args);
}
