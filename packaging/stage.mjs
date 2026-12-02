import {cp,mkdir,copyFile,chmod,writeFile} from 'node:fs/promises';
import {join} from 'node:path';
const target=process.argv[2], windows=process.platform==='win32';
await mkdir(target,{recursive:true});
const prebuilt=process.argv.includes('--desktop-only');
const android=process.argv.includes('--android-editor');
if(android){
  for(const file of ['src','package.json','LICENSE','packaging/dependency-licenses','packaging/studio.mjs','packaging/gamewaffle.svg','web-built/runtime','web-built/asset-codec','web-built/site','web-built/standalone']){
    await cp(file,join(target,file),{recursive:true});
  }
  const packages=['ws','pngjs','qoa-format','fflate','cbor-x','json5','@webgpu/glslang'];
  const seen=new Set();
  async function dependency(name){
    if(seen.has(name))return;
    seen.add(name);
    const path=join('node_modules',name);
    await cp(path,join(target,path),{recursive:true});
    const {readFile}=await import('node:fs/promises');
    for(const dep of Object.keys(JSON.parse(await readFile(join(path,'package.json'))).dependencies??{}))await dependency(dep);
  }
  for(const name of packages)await dependency(name);
}
if(android)process.exit(0);
if(!prebuilt){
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
if(!windows)for(const f of ['gamewaffle-player','gamewaffle-studio'])await chmod(join(target,f),0o755);
