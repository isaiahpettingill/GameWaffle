import { execFileSync } from 'node:child_process';
import { cp, mkdir, readFile, rename, writeFile } from 'node:fs/promises';
import { join, resolve } from 'node:path';
import { build } from 'vite';
import { roomStyles } from './room-styles.mjs';
import { starterProject } from './starter-project.mjs';
import { upgradeProjectFiles } from './v3/migrate.mjs';
import { aotMarker, cartridgeMarker, playerTemplate } from './web-export.mjs';

const options = { stdio: 'inherit' };
if (process.argv.includes('--native')) {
  const target=resolve(process.env.CARGO_TARGET_DIR||'player/target');
  execFileSync('cargo',['build','--locked','--release','--features','bundled','--manifest-path','player/Cargo.toml','--target-dir',target],options);
  const suffix = process.platform === 'win32' ? '.exe' : '';
  const name = 'gamewaffle-player' + suffix;
  await mkdir('web-built/native',{recursive:true});
  await cp(join(target,'release',name),'web-built/native/' + name);
  process.exit(0);
}
if (!process.argv.includes('--player-only')) {
  execFileSync(process.execPath,['src/build-assets.mjs'],options);
  if (process.argv.includes('--check-demo')) execFileSync(process.execPath,['src/compiler.mjs'],options);
}
execFileSync('cargo', ['build','--locked','--manifest-path','runtime/Cargo.toml','--release','--target','wasm32-unknown-unknown'], options);
await mkdir('web-built/runtime', { recursive: true });
execFileSync('wasm-bindgen', ['--target','web','--out-dir','web-built/runtime','--out-name','runtime',
  'runtime/target/wasm32-unknown-unknown/release/gamewaffle_runtime.wasm'], options);
if (!process.argv.includes('--player-only')) {
  await build();
  const starters=Object.fromEntries(await Promise.all(roomStyles.map(async ([style])=>{
    const entries=Object.entries(starterProject('',style)).map(([path,text])=>[path,new TextEncoder().encode(text)]);
    const {files}=await upgradeProjectFiles(entries);
    return [style,Object.fromEntries(files.map(([path,bytes])=>[path,new TextDecoder().decode(bytes)]))];
  })));
  await writeFile('web-built/site/starter-projects.json',JSON.stringify(starters));
  await cp('node_modules/blockly/media','web-built/site/blockly-media',{ recursive:true });
  // The same browser compiler runs in the desktop WebView and service worker.
  await build({configFile:false,base:'./',build:{target:'esnext',outDir:'web-built/site',emptyOutDir:false,
    lib:{entry:'web-studio/v3-compiler.mjs',formats:['es'],fileName:()=> 'v3-compiler.js'},
    rolldownOptions:{output:{codeSplitting:false}}}});
}
process.env.GAMEWAFFLE_STANDALONE = '1';
await build();
const player = 'web-built/standalone/player.html';
await rename(player, playerTemplate);
const template = await readFile(playerTemplate,'utf8');
const empty=template.replace(cartridgeMarker,'').replace(aotMarker,'');
await Promise.all([writeFile('web-built/standalone/gamewaffle-player.html',empty),writeFile(player,empty)]);
if (!process.argv.includes('--player-only')) {
  if(process.argv.includes('--check-demo')){
    const demo = await readFile('web-built/demo.waffle');
    const {Runtime,initSync}=await import('../web-built/runtime/runtime.js');
    initSync({module:await readFile('web-built/runtime/runtime_bg.wasm')});
    Runtime.from_cartridge(demo).free();
  }
  const {studioBuildId}=await import('./studio-build-state.mjs');
  await writeFile('web-built/studio-build-id',await studioBuildId());
}


if(process.argv.includes('--web-editor')||process.env.GAMEWAFFLE_BUILD_WEB_EDITOR==='1'){
  delete process.env.GAMEWAFFLE_STANDALONE;
  process.env.VITE_GAMEWAFFLE_WEB_STUDIO='1';
  await build();
  const site='web-built/editor';
  await rename(site+'/index.html',site+'/studio.html');
  await cp(site+'/projects.html',site+'/index.html');
  await Promise.all([
    cp('web-built/site/blockly-media',site+'/blockly-media',{recursive:true}),
    cp('web-built/site/starter-projects.json',site+'/starter-projects.json'),
    cp('web-built/standalone/player-template.html',site+'/player-template.html'),
    cp('web-built/standalone/gamewaffle-player.html',site+'/gamewaffle-player.html'),
    cp('web-studio/studio-sw.js',site+'/studio-sw.js'),
    cp('web-studio/database.js',site+'/database.js'),
  ]);
  // Bundle the compiler for the module service worker; the player never ships it.
  await build({configFile:false,base:'./',build:{target:'esnext',outDir:site,emptyOutDir:false,
    lib:{entry:'web-studio/v3-compiler.mjs',formats:['es'],fileName:()=> 'v3-compiler.js'},
    rolldownOptions:{output:{codeSplitting:false}}}});
  execFileSync('cargo',['build','--locked','--manifest-path','studio/web/Cargo.toml','--release','--target','wasm32-unknown-unknown'],options);
  await mkdir(site+'/engine',{recursive:true});
  execFileSync('wasm-bindgen',['--target','web','--out-dir',site+'/engine','--out-name','studio',
    'studio/web/target/wasm32-unknown-unknown/release/gamewaffle_studio_web.wasm'],options);
}
