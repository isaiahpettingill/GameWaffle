import {cp,mkdir,copyFile,chmod,readFile,writeFile} from 'node:fs/promises';
import {join} from 'node:path';
const target=process.argv[2], windows=process.platform==='win32';
await mkdir(target,{recursive:true});
const prebuilt=process.argv.includes('--desktop-only');
const android=process.argv.includes('--android-editor');
if(android){
  for(const file of ['src','package.json','LICENSE','packaging/dependency-licenses','packaging/studio.mjs','packaging/gamewaffle.svg','web-built/runtime','web-built/asset-codec','web-built/site','web-built/standalone']){
    await cp(file,join(target,file),{recursive:true});
  }
  const packages=['ws','pngjs','qoa-format','fflate','cbor-x','json5','@webgpu/glslang','jpeg-js','assemblyscript'];
  const seen=new Set();
  async function dependency(name){
    if(seen.has(name))return;
    seen.add(name);
    const path=join('node_modules',name);
    await cp(path,join(target,path),{recursive:true});
    for(const dep of Object.keys(JSON.parse(await readFile(join(path,'package.json'))).dependencies??{}))await dependency(dep);
  }
  for(const name of packages)await dependency(name);
}
if(android)process.exit(0);
if(process.argv.includes('--v3-compiler-only')){
  for(const file of ['src','package.json','web-built/asset-codec'])await cp(file,join(target,file),{recursive:true});
  const seen=new Set();
  async function dep(name){
    if(seen.has(name))return;seen.add(name);
    const path=join('node_modules',name);
    await cp(path,join(target,path),{recursive:true});
    for(const child of Object.keys(JSON.parse(await readFile(join(path,'package.json'))).dependencies??{}))await dep(child);
  }
  for(const name of ['assemblyscript','cbor-x','fflate','jpeg-js','json5','pngjs','qoa-format','@webgpu/glslang'])await dep(name);
  process.exit(0);
}
if(prebuilt){
  await copyFile(process.execPath,join(target,'v3-tools',windows?'node.exe':'node'));
  if(!windows)await chmod(join(target,'v3-tools/node'),0o755);
}
if(!prebuilt){
  const {execFileSync}=await import('node:child_process');
  execFileSync(process.execPath,['packaging/stage.mjs',join(target,'v3-tools'),'--v3-compiler-only'],{stdio:'inherit'});
  await copyFile(process.execPath,join(target,'v3-tools',windows?'node.exe':'node'));
  if(!windows)await chmod(join(target,'v3-tools/node'),0o755);
  for(const file of ['LICENSE','packaging/dependency-licenses','web-built/site','web-built/standalone']){
    await cp(file,join(target,file),{recursive:true});
  }
}
const releaseTag=process.env.RELEASE_TAG??process.env.GITHUB_REF_NAME??'';
if(/^v\d+\.\d+\.\d+$/.test(releaseTag))await writeFile(join(target,'release-version'),releaseTag);
const ext=windows?'.exe':'';
if(!prebuilt){
  await copyFile('studio/target/release/gamewaffle-studio'+ext,join(target,'gamewaffle-studio'+ext));
  await copyFile('player/target/release/gamewaffle-player'+ext,join(target,'gamewaffle-player'+ext));
}
const abi=(await readFile(new URL('../compiler/src/build.rs',import.meta.url),'utf8')).match(/const RUNTIME_ABI: u32 = (\d+);/)?.[1];
const playerPath=join(target,'gamewaffle-player'+ext);
const player=await readFile(playerPath);
if(!abi || !player.includes('GAMEWAFFLE_RUNTIME_ABI_'+abi+'\0') || !player.includes('GAMEWAFFLE_NATIVE_PLAYTEST_1\0')){
  throw Error(`${playerPath} does not support native playtest for runtime ABI ${abi}`);
}
if(!windows)for(const f of ['gamewaffle-player','gamewaffle-studio'])await chmod(join(target,f),0o755);
