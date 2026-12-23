import {displayProfile} from './display-profiles.mjs';
import {shaderPresets as pipelinePresets} from './shader-presets.mjs';
import {compileShader} from './shader-assets.mjs';
import {compileShaderGraph} from './compile-shader-graph.mjs';
import {createHash} from 'node:crypto';
import {atmospherePresets,bakeRoomShader,bakeShaderPreset} from './room-shaders.mjs';
import {compileColliders,tileColliders,transformColliders} from './colliders.mjs';
import {roomMapPositions,seamlessNeighbor,sharedRoomEdge,validMapPosition} from './room-geometry.mjs';
import {generateMinimap} from './minimap.mjs';
import {byteCache} from './compile-cache.mjs';
import {compileMidi} from './midi.mjs';
import {readGameScript} from './game-script.mjs';
import {readTileScript,tileTagFlags} from './tile-script.mjs';
import {resolveTileTag} from './tile-tag.mjs';
import {pixelsPerMeter} from './physics-units.mjs';
import {readRoomScriptFile} from './room-script.mjs';
import {readScriptFile} from './script-source.mjs';
import {encounterChoices,encounterTables,planRoomStyles,rotateRoom,stitchScroll} from './room-styles.mjs';
import {roomPortals} from './room-portals.mjs';
import {propertyAliases,validateCollections,moduleClass,withModuleClasses} from './collections.mjs';
import {pack} from './pack.mjs';
import {defaultFont,readBitfont} from './font.mjs';
import { initialScript, buttons, effects, platformGravity, roomBorder } from './schema.mjs';
import {initStatements,physicsModes,placementProperties} from './init-properties.mjs';
import { readFile, writeFile, readdir, mkdir } from 'node:fs/promises';
import { dirname, extname, isAbsolute, relative, resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import { decodePng, encodePng } from './png.mjs';
import { COVER_SIZE, coverCropRect } from './cover.mjs';
import {runCodec} from './asset-codec.mjs';
import { readAseprite, tagFrames } from './ase.mjs';
import jpeg from 'jpeg-js';
import {loadModules} from './modules.mjs';
import {compileV3,lowerV3} from './v3/compiler.mjs';
import { compileScript, constantType, scriptNameError, tileSizes, variableName } from './script.mjs';
import { instanceNames } from './instances.mjs';
import {resourceTables,validResourceText} from './resource-tables.mjs';

function compileLocalization(config = {locale:'',tables:{}}) {
  const {locale,tables} = config;
  if (!tables || typeof tables!=='object' || Array.isArray(tables)) throw Error('Expected language tables');
  const languages = Object.keys(tables);
  if (!languages.length && locale==='') return {locale,tables:{}};
  if (!Object.hasOwn(tables,locale)) throw Error('Select a default language');
  if (languages.length>64) throw Error('Use up to 64 languages');
  const encoded = Object.fromEntries(Object.entries(tables).map(([language,entries])=>{
    if (!/^[a-zA-Z]{2,8}(?:-[a-zA-Z0-9]{1,8})*$/.test(language) || language.length>40)
      throw Error('Invalid language code: '+language);
    if (!entries || typeof entries!=='object' || Array.isArray(entries)) throw Error('Expected a text table for '+language);
    return [language,Object.fromEntries(Object.entries(entries).map(([id,translation])=>{
      if (!variableName(id) || !safe(id) || !Object.hasOwn(tables[locale],id))
        throw Error('Add text key to the default language: '+id);
      if (!validResourceText(translation))
        throw Error('Use up to 4096 bytes of text for '+id);
      return [id,translation];
    }))];
  }));
  return {locale,tables:encoded};
}

export function projectPath(root, file) {
  const target = resolve(root, file);
  const rel = relative(root, target);
  if (rel === '..' || rel.startsWith('../') || rel.startsWith('..\\') || isAbsolute(rel))
    throw Error('File must be within the project folder');
  return target;
}

const safe = name => typeof name === 'string' && /^[a-zA-Z0-9_-]+$/.test(name)
  && !['__proto__', 'constructor', 'prototype'].includes(name);
const key = (name, label) => { if (!safe(name)) throw Error(`Invalid ${label} ID: ${name}`); return name; };
const number = (n, min, max, label) => {
  if (!Number.isFinite(n) || n < min || n > max) throw Error(`Invalid ${label}: ${n}`);
  return n;
};
const integer = (n, min, max, label) => {
  if (!Number.isInteger(n)) throw Error(`Expected an integer for ${label}`);
  return number(n, min, max, label);
};

function props(value = {}, defaultMode, pixelUnits=false) {
  const mode = value.mode ?? defaultMode;
  if (!physicsModes.includes(mode)) throw Error(`Unknown physics mode: ${mode}`);
  if (value.mass != null) number(value.mass, .0001, 100_000, 'mass');
  const friction = value.friction ?? .35;
  if (typeof friction!=='number'||!Number.isFinite(Math.fround(friction))||friction<0)
    throw Error(`Invalid friction: ${friction}. Use a finite nonnegative coefficient.`);
  return { mode, mass: value.mass, density: number(value.density ?? 1, .0001, 100_000, 'density'),
    friction, elasticity: number(value.elasticity ?? 0, 0, 1, 'elasticity'),
    category: integer(value.category ?? 1, 1, 65535, 'collision category'),
    mask: integer(value.mask ?? 65535, 0, 65535, 'collision mask'),
    group: integer(value.group ?? 0, -32768, 32767, 'collision group'),
    gravity: number(value.gravity ?? 1, -8, 8, 'gravity scale'), fixed: value.fixed ?? true,
    health: number(value.health ?? 1, .001, 1_000_000, 'health'),
    buoyancy: number(value.buoyancy ?? (pixelUnits?1:.75), 0, 4, 'fluid buoyancy'),
    drag: number(value.drag ?? 2, 0, 20, 'fluid drag'), damage: number(value.damage ?? 0, 0, 100_000, 'fluid damage per second') };
}

function blit(src, dest, x, y) {
  for (let row = 0; row < src.height; row++) {
    const from = row * src.width * 4;
    const to = ((row + y) * dest.width + x) * 4;
    src.rgba.copy(dest.rgba, to, from, from + src.width * 4);
  }
}

function transformed(source, flags) {
  const rotate = flags.includes('rot-90'), mirrorX = flags.includes('mirror-x'), mirrorY = flags.includes('mirror-y');
  const width = rotate ? source.height : source.width, height = rotate ? source.width : source.height;
  const rgba = Buffer.alloc(width * height * 4);
  for (let y = 0; y < source.height; y++) for (let x = 0; x < source.width; x++) {
    const mx = mirrorX ? source.width - x - 1 : x;
    const my = mirrorY ? source.height - y - 1 : y;
    const dx = rotate ? source.height - my - 1 : mx, dy = rotate ? mx : my;
    const from = (y * source.width + x) * 4;
    source.rgba.copy(rgba, (dy * width + dx) * 4, from, from + 4);
  }
  return { width, height, rgba };
}

const tileColliderAbi=frames=>frames.reduce((abi,frame)=>Math.max(abi,...(frame.collider??[]).map(shape=>shape.kind==='pixel_mask'?47:46)),0);
const roomLayoutKey=({size,gravity,cols,rows,solids,entities,scriptHost})=>
  createHash('sha256').update(JSON.stringify({size,gravity,cols,rows,solids,entities,scriptHost})).digest('hex');
export function importPlaytestPlayer(cart, room, sourceRoom, entity) {
  if (room===sourceRoom || !Object.hasOwn(cart.roomAuthoring,room) || !Object.hasOwn(cart.roomAuthoring,sourceRoom))
    throw Error('Choose a player from another room');
  const source=cart.rooms[sourceRoom].entities.find(spawn=>spawn.name===entity && spawn.player!=null);
  if (!source) throw Error('Choose a player from another room');
  const target=cart.rooms[room];
  if (target.entities.some(spawn=>spawn.player!=null)) throw Error('This room already has a player');
  let name=source.name;
  for (let index=1;target.entities.some(spawn=>spawn.name===name);index++) name='playtest_player_'+index;
  const cell=cart.roomAuthoring[room].playtestSpawn;
  const [x,y]=cell ? cell.map(value=>(value+.5)*target.size) : [target.width/2,target.height/2];
  const spawn={...source,name,x,y,player:0,spawnWhenConnected:false,conditions:[],persistence:null};
  const layout={...target,entities:[...target.entities,spawn]};
  layout.layoutKey=roomLayoutKey(layout);
  return {...cart,rooms:{...cart.rooms,[room]:layout}};
}

const atlasCache=byteCache(32*1024*1024);
function atlas(images) {
  const list = [...images].sort((a,b) => b[1].height - a[1].height || b[1].width - a[1].width);
  const hash=createHash('sha256');
  for(const [id,image] of list){
    hash.update(JSON.stringify([id,image.width,image.height]));
    hash.update(image.rgba);
  }
  const key=hash.digest('hex'), cached=atlasCache.get(key);
  if(cached)return cached;
  const pixels = list.reduce((total,[,image])=>total+(image.width+1)*(image.height+1),0);
  const estimate = 2 ** Math.ceil(Math.log2(Math.sqrt(Math.max(1,pixels))));
  const width = Math.max(512,Math.min(4096,estimate),...list.map(([,image])=>image.width));
  let x = 0, y = 0, height = 0;
  const entries = Object.create(null);
  for (const [id, image] of list) {
    if (x + image.width > width) { x = 0; y += height + 1; height = 0; }
    entries[id] = [x, y, image.width, image.height];
    x += image.width + 1;
    height = Math.max(height, image.height);
  }
  if (width > 4096 || y + height > 4096) throw Error('Room atlas exceeds 4096 pixels per side');
  const atlasHeight = Math.max(1, y + height);
  const image = {width, rgba:Buffer.alloc(width * atlasHeight * 4)};
  for (const [id, source] of list) blit(source, image, ...entries[id]);
  const png = encodePng(width, atlasHeight, image.rgba);
  return atlasCache.put(key,{entries,png},png.length+list.length*96);
}

const wavCache=byteCache(48*1024*1024);
function wavToQoa(bytes) {
  const key=createHash('sha256').update(bytes).digest('hex');
  const cached=wavCache.get(key);
  if(cached)return cached;
  const audio=runCodec('wav_to_qoa',bytes);
  return wavCache.put(key,audio,audio.byteLength);
}

const artFile = /\.(ase|aseprite|png|jpe?g)$/i;
const assetFile = /\.(ase|aseprite|png|jpe?g|yaff|wav|opus|ogg|oga|qoa|mid|midi|sf2|spv|spirv)$/i;
const artCache=byteCache(64*1024*1024);
async function readArt(file,read,sheet) {
  const data=await read(file);
  const png=file.toLowerCase().endsWith('.png');
  const jpg=/\.jpe?g$/i.test(file);
  const key=createHash('sha256').update(JSON.stringify([png?'png':jpg?'jpeg':'ase',sheet])).update(data).digest('hex');
  const cached=artCache.get(key);
  if(cached)return cached;
  let art;
  if(png||jpg){
    const {width,height,data:rgba}=png?decodePng(data):jpeg.decode(data,{maxResolutionInMP:17,maxMemoryUsageInMB:128});
    art=png&&sheet?sliceSheet(width,height,rgba,sheet):{width,height,tags:[],frames:[{duration:100,rgba}]};
  }else art=readAseprite(data);
  return artCache.put(key,{...art,revision:key},art.frames.reduce((bytes,frame)=>bytes+frame.rgba.length,0));
}
function sliceSheet(width,height,rgba,{frameWidth,frameHeight,rows}) {
  const w=integer(frameWidth,1,width,'frame width'), h=integer(frameHeight,1,height,'frame height');
  const columns=width/w, count=height/h;
  if(!Number.isInteger(columns)||!Number.isInteger(count)||columns*count>1024)
    throw Error('Use a grid that divides the PNG exactly and contains at most 1024 frames');
  if(!Array.isArray(rows)||rows.length!==count||new Set(rows).size!==count||
    rows.some(name=>typeof name!=='string'||!name.trim()||name.length>96||/[\x00-\x1f\x7f]/.test(name)))
    throw Error('Enter one unique name per row');
  const frames=Array.from({length:columns*count},(_,index)=>{
    const x=index%columns*w, y=Math.floor(index/columns)*h;
    const pixels=Buffer.alloc(w*h*4);
    for(let line=0;line<h;line++){
      const start=((y+line)*width+x)*4;
      pixels.set(rgba.subarray(start,start+w*4),line*w*4);
    }
    return {duration:100,rgba:pixels};
  });
  const tags=rows.map((name,row)=>({name,from:row*columns,to:(row+1)*columns-1,direction:0,repeat:0}));
  return {width:w,height:h,frames,tags};
}
export async function discoverAssets(root,store) {
  if(store)return (await store.list('assets')).filter(file=>assetFile.test(file)).sort();
  const result = [];
  async function walk(path) {
    for (const entry of await readdir(resolve(root, path), { withFileTypes: true })) {
      const file = path + '/' + entry.name;
      if (entry.isDirectory()) await walk(file);
      else if (entry.isFile() && assetFile.test(entry.name)) result.push(file);
    }
  }
  await walk('assets').catch(error => { if (error.code !== 'ENOENT') throw error; });
  return result.sort();
}

export async function previewRoomArt(file, read, frame=0, sheet) {
  if (!file?.startsWith('assets/') || file.split('/').includes('..') || !artFile.test(file)) throw Error('Choose a project image');
  const {width,height,frames}=await readArt(file,read,sheet);
  if(!Number.isInteger(frame)||frame<0||!frames[frame])throw Error('Choose an available image frame');
  return encodePng(width, height, frames[frame].rgba);
}

const coverCache = byteCache(8 * 1024 * 1024);
async function compileCover(file, crop, read) {
  if(!file)return;
  if(typeof file!=='string'||!file.startsWith('assets/')||file.split('/').includes('..')||!artFile.test(file))
    throw Error('Choose a project image for the cartridge cover');
  const {width,height,frames,revision}=await readArt(file,read);
  const {left,top,side}=coverCropRect(width,height,crop);
  const key=JSON.stringify([revision,left,top,side]);
  const cached=coverCache.get(key);
  if(cached)return cached;
  const source=frames[0].rgba;
  const data=Buffer.alloc(COVER_SIZE * COVER_SIZE * 4);
  const step=side / COVER_SIZE;
  const columns=Array.from({length:COVER_SIZE},(_,index)=>Math.floor(left + (index + .5) * step));
  for(let y=0;y<COVER_SIZE;y++){
    const row=Math.floor(top + (y + .5) * step);
    if(row<0||row>=height)continue;
    for(let x=0;x<COVER_SIZE;x++){
      const column=columns[x];
      if(column<0||column>=width)continue;
      const pixel=source.readUInt32LE((row * width + column) * 4);
      data.writeUInt32LE(pixel,(y * COVER_SIZE + x) * 4);
    }
  }
  const png=encodePng(COVER_SIZE,COVER_SIZE,data);
  return coverCache.put(key,png,png.length);
}

export async function inspectBitfont(config, read) {
  const {layout,glyphs}=await readBitfont(config,read,readArt);
  return {...layout,glyphCount:Object.keys(glyphs).length};
}

export async function describeArt(root,store,assetInfo) {
  const files = (await discoverAssets(root,store)).filter(file => artFile.test(file));
  const descriptions = await Promise.all(files.map(async file => {
    try {
      const ase = await readArt(file,store?.read ?? (name=>readFile(projectPath(root,name))),assetInfo?.[file]?.sheet);
      return [file, { tags: ase.tags.map(tag => tag.name), tagFrames:Object.fromEntries(ase.tags.map(tag=>[tag.name,tagFrames(tag)])),
        width: ase.width, height: ase.height, frames:ase.frames.length, revision:ase.revision }];
    } catch (error) {
      return [file, { error: error.message, tags: [] }];
    }
  }));
  return Object.fromEntries(descriptions);
}

function tileClips(id,tile,ase,size) {
  if(ase.width!==size || ase.height!==size)throw Error(`${id}: tile art must be ${size}×${size}`);
  const name = resolveTileTag(ase.tags.map(tag=>tag.name),tile.tag);
  if (tile.tag && name===undefined) throw Error(`Missing or ambiguous tile tag "${tile.tag}" for ${id} in ${tile.source}`);
  const tag = ase.tags.find(entry=>entry.name===name);
  const flags = tileTagFlags(name);
  const indices = tag ? tagFrames(tag) : ase.frames.map((_, i) => i);
  const inert=flags.includes('inert');
  const fluid=!inert&&flags.includes('fluid');
  const clips = flags.includes('animated') || fluid ? [indices] : indices.map(i => [i]);
  const transforms=flags.filter(flag=>['mirror-x','mirror-y','rot-90'].includes(flag));
  const groups=[transforms];
  if(flags.includes('mirror-all')){
    const flip=(transform,axis)=>transform.includes(axis)?transform.filter(flag=>flag!==axis):[...transform,axis];
    const x=flip(transforms,'mirror-x'),y=flip(transforms,'mirror-y');
    groups.push(x,y,flip(x,'mirror-y'));
  }
  // Keep the existing group indices used by painted cells and tile scripts.
  const enabled=['mirror-x','mirror-y','rot-90'].filter(flag=>transforms.includes(flag)||
    (flag!=='rot-90'&&flags.includes('mirror-all')));
  for(let mask=0;mask<(1<<enabled.length);mask++){
    const group=enabled.filter((_,index)=>mask&(1<<index));
    if(!groups.some(existing=>existing.length===group.length&&group.every(flag=>existing.includes(flag))))
      groups.push(group);
  }
  return {groups,clips,inert,mode:inert?'none':fluid?'fluid':'static'};
}

export async function previewTiles(tiles,size,read,assetInfo) {
  const sources=new Map(), result=Object.create(null);
  for(const [id,tile] of Object.entries(tiles)){
    key(id,'tile');
    if(!sources.has(tile.source))sources.set(tile.source,await readArt(tile.source,read,assetInfo?.[tile.source]?.sheet));
    const ase=sources.get(tile.source);
    const {groups,clips,inert,mode}=tileClips(id,tile,ase,size);
    result[id]={mode:inert?mode:tile.physics?.mode??mode,authoredVariants:clips.length,variants:groups.flatMap(flags=>clips.map(([index])=>{
      const base={width:ase.width,height:ase.height,rgba:ase.frames[index].rgba};
      const image=flags.length?transformed(base,flags):base;
      return encodePng(image.width, image.height, image.rgba);
    }))};
  }
  return result;
}

function components(value) {
  if(value==null)return [];
  if(!Array.isArray(value) || value.length>32 || value.some(name=>!variableName(name)))
    throw Error('Use up to 32 entity tag names with letters, numbers, and underscores');
  return [...new Set(value)];
}

function respawnRule(config,flags) {
  if(config==null || config.mode==='default')return;
  if(!['never','on_entry','delay'].includes(config.mode))throw Error('Choose a respawn rule');
  if(config.mode!=='delay')return {mode:config.mode};
  const ticks=integer(config.ticks??60,1,216000,'respawn delay');
  if(config.flag && !Object.hasOwn(flags??{},config.flag))throw Error('Unknown respawn flag: '+config.flag);
  return {mode:config.mode,ticks,flag:config.flag??null,when:config.when??true};
}

export async function readModuleClasses(root,store,read,changedModule){
  const classTypes=Object.create(null);
  {
    const list=store?.list?await store.list('scripts/modules').catch(error=>{if(error.code==='ENOENT')return [];throw error;}):
      (await readdir(projectPath(root,'scripts/modules')).catch(error=>{if(error.code==='ENOENT')return [];throw error;})).map(name=>'scripts/modules/'+name);
    if(changedModule)list.push('scripts/modules/'+changedModule+'.as');
    for(const path of new Set(list)){
      const id=/^scripts\/modules\/([A-Za-z_]\w*)\.(?:ws|as)$/.exec(path)?.[1];if(!id)continue;
      const unit=(await loadModules({imports:[id]},read))[id],fields=moduleClass(id,unit);
      if(fields)classTypes[id]=fields;
    }
  }
  return classTypes;
}
export async function compileProject(root, { project: draft, scripts = new Map(), store, changedModule } = {}) {
  if (!store && root.endsWith('.waffleproj')) store=await (await import('./project-store.mjs')).projectStore(root);
  const read = store?.read ?? ((name,encoding)=>readFile(projectPath(root,name),encoding));
  const project = draft ?? JSON.parse(await read('project.json','utf8'));
  const {colorProfile,displayMode}=displayProfile(project);
  const fontColor=project.fontColor;
  if(fontColor!=null&&(typeof fontColor!=='string'||!/^#[0-9a-f]{6}$/i.test(fontColor)))
    throw Error('Choose a font color such as #a6e3a1');
  const defaultTextColor=fontColor==null?undefined:[1,3,5].map(offset=>parseInt(fontColor.slice(offset,offset+2),16));
  const packArt=images=>atlas(new Map([...images].map(([id,image])=>{
    const terminal=displayMode==='ascii'&&!/^(ui\/font|shader\/|post\/)/.test(id);
    if(id.startsWith('ui/font-mask')||colorProfile==='original'&&!terminal)return [id,image];
    const {width,height,rgba}=image;
    return [id,{width,height,rgba:runCodec('convert_art',colorProfile,terminal,width,height,rgba)}];
  })));
  const background=color=>{
    color??=displayMode==='pixel'&&colorProfile==='black-white'?'#ffffff':'#101a23';
    if(colorProfile==='two-bit')return '#ffffff';
    if(colorProfile==='original'||!/^#[0-9a-f]{6}$/i.test(color))return color;
    const rgba=Buffer.from(color.slice(1)+'ff','hex');
    const [r,g,b]=runCodec('convert_art',colorProfile,false,1,1,rgba);
    return '#'+Buffer.from([r,g,b]).toString('hex');
  };
  const pixelUnits=project.physicsUnits==='pixels';
  const colliderMass=project.physicsModel==='collider';
  if(project.physicsModel!=null&&!['legacy','collider'].includes(project.physicsModel))throw Error('Choose a supported physics model');
  const gravityScale=pixelUnits?pixelsPerMeter:1;
  const gameUnit=scripts.get('game')??await readGameScript(project,read);
  const declarations=gameUnit?.declarations;
  const classTypes=project.scriptRuntime==='v3'?await readModuleClasses(root,store,read,changedModule):{};
  const collections=validateCollections(withModuleClasses(gameUnit?.collections,classTypes));
  const flagValues={...project.flags,...declarations?.flags};
  const initialGlobals=Object.fromEntries(Object.entries(declarations?.globals??{}).map(([name,value])=>{
    const type=constantType(value);
    const reason=scriptNameError(name);
    if(reason)throw Error('Game global '+JSON.stringify(name)+': '+reason);
    if(!type)throw Error('Game global '+JSON.stringify(name)+' requires a literal value');
    return [{integer:'',real:'real.',boolean:'bool.',string:'text.'}[type]+name,
      type==='real'?String(value.real):type==='boolean'?String(+value):String(value)];
  }));
  const controls=Object.fromEntries(buttons.map((name,i)=>[name,1<<i]));
  const bindings=Object.entries(declarations?.controls??project.controls??{});
  if(bindings.length>64)throw Error('Use up to 64 input actions.');
  for(const [id,keys] of bindings){
    if(!variableName(id)||Object.hasOwn(controls,id)||!Array.isArray(keys)||!keys.length||keys.some(key=>!buttons.includes(key)))throw Error('Invalid input action: '+id);
    controls[id]=keys.reduce((mask,key)=>mask|(1<<buttons.indexOf(key)),0);
  }
  const localization = compileLocalization(resourceTables(project.localization,declarations?.resources));
  const menus=Object.fromEntries(Object.entries(declarations?.menus??project.menus??{}).map(([id,menu])=>{
    if(!variableName(id)||!safe(id)||typeof menu.title!=='string'||!Array.isArray(menu.options)||!menu.options.length||menu.options.length>8)
      throw Error('Give menu '+id+' a title and one to eight options');
    for(const label of [menu.title,...menu.options]){
      if(typeof label!=='string'||!label.trim()||Buffer.byteLength(label)>256)throw Error('Invalid label in menu '+id);
      if(label.startsWith('text.')&&!Object.hasOwn(localization.tables[localization.locale]??{},label.slice(5)))
        throw Error('Add text key '+label.slice(5)+' for menu '+id);
    }
    return [id,{title:menu.title,options:menu.options,...(menu.fullScreen===true?{fullScreen:true}:{})}];
  }));
  const events={...project.events,...declarations?.events};
  if(typeof events!=='object'||Array.isArray(events)||Object.keys(events).length>256
    ||Object.entries(events).some(([id,label])=>!variableName(id)||typeof label!=='string'||!label.trim()||label.length>100))
    throw Error('Use up to 256 named events in the Game script');
  const allShaders={...pipelinePresets},usedShaders=new Set();
  for(const [id,shader] of Object.entries(project.shaders??{})){
    if(!variableName(id)||typeof shader?.source!=='string'||!/^assets\/.+\.(spv|spirv)$/i.test(shader.source))
      throw Error('Choose a SPIR-V asset for shader '+id);
    try{
      const definition=shader.graph
        ? await compileShaderGraph(shader.graph) : await compileShader(await read(shader.source));
      allShaders[id]={...definition,title:shader.title??id};
    }catch(error){throw Error('Shader '+(shader.title??id)+': '+error.message);}
  }
  const registry={v3:project.scriptRuntime==='v3',pixelUnits,rooms:project.rooms,shaders:allShaders,tiles:project.tiles??{},fonts:{...project.bitfonts,builtin:true},controls,menus,events,sounds:project.audio??{},roomScript:false,
    sprites:project.sprites??{},flags:flagValues,constants:gameUnit?.constants,collections,items:project.items??{},
    propertyAliases:propertyAliases({...project.variables,...declarations?.globals},flagValues,project.items),text:localization.tables[localization.locale]??{}};
  if(changedModule){
    const modules=await loadModules({imports:[changedModule]},read);
    const scope={...registry,moduleScript:true,staticOwner:'module:'+changedModule};
    compileScript(modules[changedModule],modules,undefined,scope);
    if(registry.v3)lowerV3(modules[changedModule],{modules,owner:scope.staticOwner,registry:scope,engineBridge:true});
  }
  const v3=project.scriptRuntime==='v3';
  if(project.scriptRuntime!=null&&!['v2','v3'].includes(project.scriptRuntime))throw Error('Unknown script runtime');
  async function compileUnit(unit, refs){
    const modules=await loadModules(unit,read);
    const script=compileScript(unit,modules,undefined,refs);
    if(v3&&Object.keys(script.events).length){
      // Compile each event independently so a module has a single entry and
      // a small compilation/instantiation cost.
      for(const [event,encoded] of Object.entries(script.events)){
        const artifact=await compileV3(unit,{modules,owner:refs?.staticOwner,registry:refs,engineBridge:true,eventFilter:event});
        const entry=artifact.manifest.events[event];
        if(!entry)throw Error("V3 event has no executable blocks: "+event);
        encoded.v3={wasm:artifact.wasm,entry:entry.entry,states:entry.states,export:entry.export,debug:entry.debug,imports:artifact.manifest.imports};
      }
    }
    return script;
  }
  const gameScript=gameUnit?await compileUnit(gameUnit,{...registry,gameScript:true,roomScript:true,staticOwner:'game'}):null;
  const frames = new Map(), sources = new Map();
  async function source(file, asSheet=false) {
    const sheet=asSheet?project.assetInfo?.[file]?.sheet:undefined;
    const key=JSON.stringify([file,Boolean(sheet)]);
    if (!sources.has(key)) sources.set(key, await readArt(file,read,sheet));
    return sources.get(key);
  }
  function register(id, ase, index, flags = []) {
    const frame = ase.frames[index];
    const base = { width: ase.width, height: ase.height, rgba: frame.rgba };
    frames.set(id, flags.length ? transformed(base, flags) : base);
    return { image: id, ms: frame.duration };
  }

  const scriptAbi=script=>script?.requiresAbi45?45:script?.requiresAbi44?44:script?.requiresAbi43?43:script?.requiresAbi42?42:script?.requiresAbi41?41:script?.requiresAbi37?37:script?.requiresAbi36?36:script?.requiresAbi35?35:script?.requiresAbi34?34:script?.requiresAbi33?33:script?.requiresAbi32?32:script?.requiresAbi31?31:script?.requiresAbi30?30:script?.requiresAbi28?28:script?.requiresAbi27?27:script?.requiresAbi26?26:script?.requiresAbi25?25:script?.requiresAbi24?24:script?.requiresAbi21?21:script?.requiresAbi20?20:script?.requiresAbi19?19:script?.requiresAbi18?18:script?.requiresAbi17?17:script?.requiresAbi16?16:script?.requiresAbi15?15:script?.requiresAbi14?14:script?.requiresAbi13?13:script?.requiresAbi12?12:script?.requiresAbi10?10:9;
  const startupMenu=gameScript?.definition?.startup_menu??project.startupMenu??'';
  if(startupMenu&&!menus[startupMenu]?.fullScreen)throw Error('Choose a full-screen menu for Startup menu screen');
  const cameraDeadZoneY=integer(project.cameraDeadZoneY??0,0,64,'vertical camera dead zone');
  let runtimeAbi=Math.max(v3?48:0,cameraDeadZoneY?47:0,defaultTextColor?40:displayMode!=='standard'?39:colorProfile==='original'?0:38,scriptAbi(gameScript),gameUnit?12:9,pixelUnits?19:0,Object.values(menus).some(menu=>menu.fullScreen)?29:0);
  let usesColliderMass=false;
  const explicitDensity=new WeakSet();
  function compilePhysics(source, defaultMode, label, inherited){
    const value={...inherited,...source};
    const setsDensity=Object.hasOwn(source,'density')?source.density!=null:explicitDensity.has(inherited);
    if(colliderMass&&value.mass!=null){
      if(setsDensity)throw Error(`${label}: choose fixed mass or density, not both. Remove one property.`);
      if((value.mode??defaultMode)!=='dynamic')throw Error(`${label}: fixed mass requires a Dynamic body.`);
      usesColliderMass=true;
      runtimeAbi=Math.max(runtimeAbi,28);
    }
    const physics=props(value,defaultMode,pixelUnits);
    if(setsDensity)explicitDensity.add(physics);
    return physics;
  }
  let tileSensing=Boolean(gameScript?.tileSensing);
  let assignsPlayer=Boolean(gameScript?.assignsPlayer);
  for(const id of gameScript?.shaderUses??[])usedShaders.add(id);
  const sprites = Object.create(null), dependencies = new Map(), entityTypes=new Map();
  const hudSprites=new Set(gameScript?.hudSprites);
  const hudFonts=new Set(gameScript?.fontUses);
  let usesTextColor=Boolean(gameScript?.usesTextColor);
  if(startupMenu || Object.keys(gameScript?.events??{}).length)sprites['@game']={clips:{},program:gameScript?.events??{},
    physics:props(undefined,'none'),width:1,height:1,layer:0,animation:'default',team:0};
  for (const [id, asset] of Object.entries(project.sprites ?? {})) {
    key(id, 'sprite');
    const ase = await source(asset.source,true);
    const all = ase.frames.map((_, i) => register(`sprite/${id}/${i}`, ase, i));
    const clips = Object.create(null);
    const clip=(frames,repeat)=>({frames,repeat,durationMs:frames.reduce((ms,frame)=>ms+Math.max(1,frame.ms),0)});
    const firstRow=project.assetInfo?.[asset.source]?.sheet&&ase.tags[0];
    clips.default=clip(firstRow?all.slice(0,firstRow.to+1):all,0);
    for (const tag of ase.tags) clips[tag.name]=clip(tagFrames(tag).map(i=>all[i]),tag.repeat);
    const unit=scripts.get(id)??(asset.script?(await readScriptFile(read,asset.script)).unit:null);
    const script=unit||v3?await compileUnit(unit??initialScript(asset),{...registry,staticOwner:'entity:'+id}):compileScript(initialScript(asset));
    const sprite=placementProperties(asset,script.definition);
    entityTypes.set(id,sprite);
    if(sprite.gravityMode!=null && !['room','script'].includes(sprite.gravityMode))throw Error('Invalid gravity control for '+id);
    if(sprite.emitter && (!effects.includes(sprite.emitter.effect) || !Number.isInteger(sprite.emitter.rate) || sprite.emitter.rate<1 || sprite.emitter.rate>240
      || (sprite.emitter.offset!=null && (!Array.isArray(sprite.emitter.offset)||sprite.emitter.offset.length!==2||sprite.emitter.offset.some(value=>!Number.isFinite(value)||Math.abs(value)>4096)))))
      throw Error('Invalid particle emitter for '+id);
    runtimeAbi=Math.max(runtimeAbi,scriptAbi(script));
    for(const target of script.hudSprites)hudSprites.add(target);
    tileSensing||=script.tileSensing;
    assignsPlayer||=script.assignsPlayer;
    dependencies.set(id,script.dependencies);
    usesTextColor||=script.usesTextColor;
    for(const font of script.fontUses)hudFonts.add(font);
    const scale=number(sprite.scale??1,Number.MIN_VALUE,8192,'sprite scale');
    const width=number(sprite.width??ase.width,1,8192,'sprite width');
    const height=number(sprite.height??ase.height,1,8192,'sprite height');
    if(colliderMass&&sprite.gravityMode==='room'&&script.scriptGravity)
      throw Error(`${id}: apply_gravity requires Script-controlled gravity. Change Gravity control or remove the call.`);
    sprites[id] = { clips, components:components(sprite.components), respawn:respawnRule(sprite.respawn,flagValues), scriptJump:sprite.legacyBuiltInJump==null?script.scriptJump:!sprite.legacyBuiltInJump, scriptGravity:sprite.gravityMode!=null?sprite.gravityMode==='script':Boolean(sprite.scriptGravity||script.scriptGravity), program:script.events, physics: compilePhysics({...sprite.physics,...script.initPhysics},'none',id),
      width:number(width*scale,1,8192,'scaled sprite width'),height:number(height*scale,1,8192,'scaled sprite height'),
      layer: sprite.layer ?? 0, animation: sprite.animation ?? 'default',
      emitter:sprite.emitter?{effect:sprite.emitter.effect,rate:sprite.emitter.rate,offset:sprite.emitter.offset??[0,0]}:null, alwaysActive:sprite.alwaysActive??false, team: sprite.team ?? 0, projectile: sprite.projectile };
    if(sprite.collider!=='box'||Object.keys(sprite.frameColliders??{}).length){
      const config=compileColliders(sprite,ase,sprites[id],id);
      for(const [key,value] of Object.entries(config))if(value)sprites[id][key]=value;
    }
  }
  for (const [id, targets] of dependencies) for (const target of targets) {
    if (!Object.hasOwn(sprites,target)) throw Error(`Sprite "${id}" adds an instance of unknown sprite "${target}"`);
  }
  const size = project.tileSize ?? 24;
  if (!tileSizes.includes(size)) throw Error('Set the tile size to 8, 16, 24, or 32 pixels');
  function variables(values, flags) {
    return Object.fromEntries(Object.entries(values ?? {}).map(([name,value])=>{
      const reason=scriptNameError(name);
      if(reason)throw Error('Name '+JSON.stringify(name)+': '+reason);
      if (!(flags ? typeof value === 'boolean' : Number.isSafeInteger(value))) {
        throw Error(`Invalid initial value for ${name}`);
      }
      return [name,value];
    }));
  }
  const globals = variables(project.variables,false), flags = variables(flagValues,true);
  function conditions(...sources){
    return sources.filter(s=>s?.flag).map(s=>{
      if(!Object.hasOwn(flags,s.flag))throw Error('Unknown condition flag: '+s.flag);
      return [s.flag,s.when??true];
    });
  }
  const legacyCamera=gameUnit?undefined:project.camera;
  const camera = {
    min_width:integer(legacyCamera?.min_width??128,128,512,'camera minimum width'),
    min_height:integer(legacyCamera?.min_height??128,128,512,'camera minimum height'),
    max_width:integer(legacyCamera?.max_width??512,128,512,'camera maximum width'),
    max_height:integer(legacyCamera?.max_height??512,128,512,'camera maximum height'),
    zoom:integer(legacyCamera?.zoom??2,1,8,'camera pixel zoom'),
  };
  if (camera.min_width>camera.max_width || camera.min_height>camera.max_height) throw Error('Camera minimum exceeds maximum');
  const resolution=legacyCamera?.resolution;
  if(resolution!=null){
    if(!Array.isArray(resolution)||resolution.length!==2)throw Error('Set the resolution width and height');
    camera.resolution=resolution.map(value=>integer(value,64,512,'screen resolution'));
    runtimeAbi=Math.max(runtimeAbi,11);
  }
  const tiles = Object.create(null);
  for (const [id, tile] of Object.entries(project.tiles ?? {})) {
    key(id, 'tile');
    const ase = await source(tile.source,true);
    const {groups,clips,inert,mode}=tileClips(id,tile,ase,size);
    const shapes=tileColliders(tile,ase);
    const variantGroups=groups.map((flags,group)=>clips.map((indices,v)=>indices.map((i,f)=>{
      const frame=register(`tile/${id}/${group*clips.length+v}/${f}`,ase,i,flags);
      const collider=transformColliders(shapes[i],flags);
      return collider?{...frame,collider}:frame;
    })));
    tiles[id] = {
      variants: variantGroups.flat(), authoredVariants:clips.length,
      physics: props(inert?undefined:tile.physics, mode,pixelUnits),inert,
      hosts:[],variantPhysics:[],settings:[],
    };
    const compiled=tiles[id];
    const unit=scripts.get('tile:'+id)??await readTileScript(id,tile,compiled.variants.length,read);
    if(!unit){
      if(!inert)compiled.physics=compilePhysics(tile.physics??{},mode,id);
      continue;
    }
    const script=await compileUnit(unit,{...registry,tileScript:true,inertTile:inert,staticOwner:'tile:'+id});
    if(colliderMass&&script.scriptGravity)throw Error(`${id}: apply_gravity is not supported on tiles.`);
    const variantPhysics=inert?undefined:compilePhysics({...tile.physics,...script.initPhysics},mode,id);
    assignsPlayer||=script.assignsPlayer;
    for(const target of script.hudSprites)hudSprites.add(target);
    usesTextColor||=script.usesTextColor;
    for(const font of script.fontUses)hudFonts.add(font);
    const hasEvents=Object.keys(script.events).length>0;
    if(hasEvents){
      runtimeAbi=Math.max(runtimeAbi,scriptAbi(script),12,tileColliderAbi(compiled.variants.flat()));
      tileSensing||=script.tileSensing;
    }
    const sequences=variantGroups.map(group=>group.flat());
    for(let variant=0;variant<compiled.variants.length;variant++){
      if(script.definition)compiled.settings[variant]=placementProperties(tile,script.definition);
      if(script.initPhysics&&!inert)compiled.variantPhysics[variant]=variantPhysics;
      // A variant with only baked properties has no runtime script host.
      if(!hasEvents)continue;
      const name='@tile/'+id+'/'+variant;
      const clip=frames=>({frames,repeat:0,durationMs:frames.reduce((total,frame)=>total+frame.ms,0)});
      const sequence=sequences[Math.floor(variant/compiled.authoredVariants)];
      const animations={default:clip([compiled.variants[variant][0]]),sequence:clip(sequence)};
      for(const [index,frame] of sequence.entries())animations['frame_'+index]=clip([frame]);
      sprites[name]={clips:animations,program:script.events,physics:compiled.variantPhysics[variant]??compiled.physics,width:size,height:size,layer:0,animation:'default',team:0};
      dependencies.set(name,script.dependencies);
      compiled.hosts[variant]=name;
    }

  }

  const audio = Object.create(null);
  for (const [id, config] of Object.entries(project.audio ?? {})) {
    key(id, 'audio');
    const asset = typeof config === 'string' ? { source: config } : config;
    const extension = extname(asset.source).slice(1).toLowerCase();
    if (!['wav','ogg','oga','opus','qoa','mid','midi'].includes(extension)) throw Error(`Unsupported audio format: ${extension}`);
    const data = await read(asset.source);
    if(extension==='mid'||extension==='midi'){
      if(typeof asset.soundFont!=='string'||!/\.sf2$/i.test(asset.soundFont))throw Error(`Choose a SoundFont (.sf2) for ${id}`);
      audio[id]={format:'qoa',data:await compileMidi(data,await read(asset.soundFont))};
    }else audio[id] = extension === 'wav' && asset.compress !== false
      ? { format: 'qoa', data: wavToQoa(data) } : { format: extension, data };
  }

  const items=Object.create(null),itemIcons=new Map();
  for(const [id,item] of Object.entries(project.items??{})){
    if(!variableName(id))throw Error('Invalid item ID '+id);
    if(item.flag && !variableName(item.flag))throw Error('Invalid item flag '+item.flag);
    if(item.label?.startsWith('text.')&&!Object.hasOwn(localization.tables[localization.locale]??{},item.label.slice(5)))
      throw Error('Add text key '+item.label.slice(5)+' for item '+id);
    items[id]={consumable:item.consumable===true,flag:item.flag||null,...(item.label?{label:item.label}:{})};
    if(item.icon){const art=await source(item.icon);itemIcons.set('ui/item/'+id,{width:art.width,height:art.height,rgba:art.frames[0].rgba});}
  }
  const builtinFont=defaultFont();
  const namedFonts=new Map();
  async function loadFont(id){
    if(!namedFonts.has(id))namedFonts.set(id,id==='builtin'?builtinFont:await readBitfont(project.bitfonts[id],read,readArt));
    return namedFonts.get(id);
  }
  let font=builtinFont;
  const defaultFontId=gameScript?.definition?.default_font??project.activeBitfont;
  if(defaultFontId && !['builtin','legacy'].includes(defaultFontId)){
    const config=project.bitfonts?.[defaultFontId];
    if(!config)throw Error('Choose an installed bitfont');
    font=await loadFont(defaultFontId);
  }else if(project.font && defaultFontId!=='builtin'){
    const image=await source(project.font);
    const characters=[...(project.fontCharacters??'')];
    const height=Math.ceil((96+characters.length)/16)*8;
    if(characters.length>4096 || new Set(characters).size!==characters.length ||
      characters.some(character=>character.codePointAt(0)<128 || /\s/u.test(character))) {
      throw Error('List unique non-ASCII bitmap glyphs in sheet order');
    }
    if(image.width!==96 || image.height!==height)throw Error(`Use a 96 × ${height} pixel bitmap font sheet`);
    font={width:96,height,rgba:image.frames[0].rgba,
      glyphs:Object.fromEntries(characters.map((character,index)=>[character,96+index]))};
  }
  const roomScripts=new Map(),roomExits=new Map();
  for (const [id, room] of Object.entries(project.rooms ?? {})) {
    key(id, 'room');
    const unit=scripts.get('room:'+id)??(await readRoomScriptFile(id,room,read)).unit;
    if(unit){
      const script=await compileUnit(unit,{...registry,roomScript:true,staticOwner:'room:'+id});
      assignsPlayer||=script.assignsPlayer;
      roomScripts.set(id,{unit,script});
      for(const target of script.hudSprites)hudSprites.add(target);
      usesTextColor||=script.usesTextColor;
      for(const font of script.fontUses)hudFonts.add(font);
    }
    const routes={...room.exits};
    for(const [edge,exit] of roomScripts.get(id)?.script.exits??[]){
      if(exit.targets.length)routes[edge]=exit;
      else delete routes[edge];
    }
    roomExits.set(id,routes);
  }
  const mapRooms=Object.fromEntries(Object.entries(project.rooms??{}).map(([id,room])=>{
    if(room.mapPosition!==undefined&&!validMapPosition(room.mapPosition))throw Error('Invalid world map position in '+id);
    return [id,{cols:integer(room.cols,1,Math.floor(4096/size),'room columns'),
      rows:integer(room.rows,1,Math.floor(4096/size),'room rows'),mapPosition:room.mapPosition,exits:roomExits.get(id)}];
  }));
  const mapPositions=roomMapPositions(mapRooms,mapRooms,project.start);
  const generationRooms=Object.fromEntries(Object.entries(project.rooms).map(([id,room])=>{
    const generation=roomScripts.get(id)?.script.generation;
    if(generation&&room.generation)throw Error(`${id}: define room generation in Settings or the Room script, not both`);
    return [id,generation?{...room,generation}:room];
  }));
  const stylePlan=planRoomStyles({...project,rooms:generationRooms},id=>roomScripts.get(id)?.script.definition?.room_view??project.rooms[id].view??
    (Math.abs(project.rooms[id].gravity??platformGravity)<.01?'top_down':'platformer'),size);
  if(stylePlan.roots.size)runtimeAbi=Math.max(runtimeAbi,28);
  const encounterPools=encounterTables(project.encounters,sprites);
  const playerSprites=new Set(assignsPlayer?Object.keys(project.sprites??{}):[]);
  if(!assignsPlayer)for(const [id,room] of Object.entries(project.rooms??{})){
    const names=instanceNames(room.entities??[]);
    for(const [index,entry] of (room.entities??[]).entries()){
      const placement=placementProperties(entry,roomScripts.get(id)?.script.instances?.get(names[index]));
      if(placement.player!=null)playerSprites.add(placement.sprite);
    }
  }
  const carryPlayers=(Object.keys(mapRooms).length>1||stylePlan.roots.size>0)&&playerSprites.size>0;
  if(carryPlayers)runtimeAbi=Math.max(runtimeAbi,23);
  function includeLayerSprites(images,ids){
    for(const id of ids){
      const sprite=sprites[id];
      for(const frame of (sprite.clips[sprite.animation]??sprite.clips.default).frames)
        images.set(frame.image,frames.get(frame.image));
    }
  }
  const hudFrames=new Map();
  includeLayerSprites(hudFrames,hudSprites);
  const rooms = Object.create(null), atlases = Object.create(null), roomPreviewBackgrounds=Object.create(null), roomAuthoring=Object.create(null);
  const scrollArt=new Map();
  const compiledRoomIds=[...Object.keys(mapRooms),...stylePlan.extra.keys()];
  for (const id of compiledRoomIds) {
    const generated=stylePlan.extra.get(id), sourceId=generated?.source??id;
    const original=project.rooms[sourceId], turns=generated?.turns??0;
    const room=turns?rotateRoom(original,size,turns):original;
    const authored=roomScripts.get(sourceId);
    const settings=authored?{}:room;
    const cols = integer(room.cols, 1, Math.floor(4096 / size), 'room columns');
    const rows = integer(room.rows, 1, Math.floor(4096 / size), 'room rows');
    const width = cols * size, height = rows * size;
    const seamlessEdges=new Map();
    for(const edge of generated?[]:Object.keys(mapRooms[id].exits)){
      const target=seamlessNeighbor(mapRooms,id,edge);
      if(!target)continue;
      const span=sharedRoomEdge(mapRooms,mapPositions,id,edge,target);
      seamlessEdges.set(edge,span&&[span.offset*size,span.start*size,span.end*size]);
      const route=mapRooms[id].exits[edge];
      const back=seamlessNeighbor(mapRooms,target,{left:'right',right:'left',up:'down',down:'up'}[edge]);
      if(span&&(route.flag||back!==id||span.offset||span.start||span.end!==(edge==='left'||edge==='right'?rows:cols)))
        runtimeAbi=Math.max(runtimeAbi,23);
    }
    const view = authored?.script.definition?.room_view ?? room.view ?? (Math.abs(room.gravity ?? platformGravity) < .01 ? 'top_down' : 'platformer');
    if (!['platformer','top_down'].includes(view)) throw Error(`Unknown room view: ${view}`);
    const gravity = view === 'top_down'?0:number(settings.gravity??platformGravity*gravityScale,-100*gravityScale,100*gravityScale,'room gravity')/gravityScale;
    const cameraZoom = number(settings.cameraZoom ?? 1, .25, 4, 'default camera zoom');
    if(cameraZoom!==1)runtimeAbi=Math.max(runtimeAbi,10);
    const bottomInset=Math.min(rows-1,integer(settings.cameraBottomInset??0,0,1023,'bottom camera inset'));
    if(bottomInset)runtimeAbi=Math.max(runtimeAbi,11);
    const ySort = settings.ySort ?? view === 'top_down';
    const images = new Map(hudFrames), baked = [], entities = [], solids = [], blockers = new Set();
    includeLayerSprites(images,authored?.script.backgroundSprites??[]);
    if (settings.backgroundImage) {
      const art=await source(settings.backgroundImage);
      images.set('room/background',{width:art.width,height:art.height,rgba:art.frames[0].rgba});
      const parallax=number(settings.backgroundParallax??1,0,1,'background scroll');
      baked.push({image:'room/background',layer:-10001,x:0,y:0,width,height,...(parallax===1?{}:{parallax})});
    }
    const rotatedFrames=new Map();
    const rotateFrame=frame=>{
      if(!turns)return frame;
      if(!rotatedFrames.has(frame.image)){
        const image=`${frame.image}/rotate${turns}`;
        const flags=turns===1?['rot-90']:turns===2?['mirror-x','mirror-y']:['rot-90','mirror-x','mirror-y'];
        frames.set(image,transformed(frames.get(frame.image),flags));
        const collider=transformColliders(frame.collider,flags);
        rotatedFrames.set(frame.image,{...frame,image,...(collider?{collider}:{})});
      }
      return rotatedFrames.get(frame.image);
    };
    const usedSprites = new Set();
    function includeSprite(sprite) {
      if (usedSprites.has(sprite)) return;
      const definition = sprites[sprite];
      if (!definition) throw Error(`Unknown sprite: ${sprite}`);
      usedSprites.add(sprite);
      for (const clip of Object.values(definition.clips)) for (const frame of clip.frames) images.set(frame.image, frames.get(frame.image));
      if (definition.projectile) includeSprite(definition.projectile);
      for (const target of dependencies.get(sprite)) includeSprite(target);
    }
    async function includeBackgrounds(paths){
      for(const path of paths){
        const art=await source(path);
        images.set('room/background/'+path,{width:art.width,height:art.height,rgba:art.frames[0].rgba});
      }
    }
    await includeBackgrounds(gameScript?.backgroundUses??[]);
    if(carryPlayers)for(const sprite of playerSprites)includeSprite(sprite);
    for(const sprite of gameScript?.dependencies??[])includeSprite(sprite);
    for(const kind of gameScript?.shaderPresets??[])bakeShaderPreset(kind,images);
    let previewBackground=settings.background;
    let scriptHost, scriptBorder=gameScript?.scriptBorder,roomTileSensing=tileSensing;
    const tileCells=new Map();
    if(authored){
      const {unit,script}=authored;
      const init=initStatements(unit);
      const background=init.findLast(block=>block.op==='set_room_background_image');
      previewBackground=init.findLast(block=>block.op==='set_room_background')?.color;
      roomPreviewBackgrounds[id]=background?.image??'';
      runtimeAbi=Math.max(runtimeAbi,scriptAbi(script));
      roomTileSensing||=script.tileSensing;
      for(const id of script.shaderUses)usedShaders.add(id);
      if (Object.keys(script.events).length) {
        scriptBorder||=script.scriptBorder;
        scriptHost='@room/'+id;
        sprites[scriptHost]={clips:{},program:script.events,physics:props(undefined,'none'),
          width:1,height:1,layer:0,animation:'default',team:0};
        for (const sprite of script.dependencies) includeSprite(sprite);
        await includeBackgrounds(script.backgroundUses);
        for (const kind of script.shaderPresets) bakeShaderPreset(kind,images);
      }
    }
    const players = new Set();
    const playerSlots=Object.create(null), collision=[];
    const names = instanceNames(room.entities ?? []);
    const usedNames = new Set();
    for (const [index, placement] of (room.entities ?? []).entries()) {
      const name = names[index];
      const entry=placementProperties(placement,authored?.script.instances?.get(name));
      includeSprite(entry.sprite);
      if (typeof name !== 'string' || !name.trim() || name.length > 64 || /[\x00-\x1f\x7f]/.test(name)) {
        throw Error(`Invalid instance name in room "${id}"`);
      }
      if (usedNames.has(name)) throw Error(`Duplicate instance name "${name}" in room "${id}"`);
      usedNames.add(name);
      const definition = sprites[entry.sprite];
      if (entry.layer != null) integer(entry.layer, -10000, 10000, 'instance visual layer');
      const animation = entry.animation != null && Object.hasOwn(definition.clips, entry.animation) ? entry.animation : undefined;
      if (entry.flipX != null && typeof entry.flipX !== 'boolean') throw Error(`Invalid facing for instance "${name}"`);
      number(entry.x, 0, width, 'entity x');
      number(entry.y, 0, height, 'entity y');
      if (entry.player != null) {
        integer(entry.player, 0, 3, 'player slot');
        if (players.has(entry.player)) throw Error(`Duplicate player slot in ${id}`);
        players.add(entry.player);
        playerSlots[name]=entry.player;
      }
      if(entry.spawnWhenConnected){
        if(entry.player==null)throw Error('Assign a player slot to '+name+' before using spawn_when_connected');
        runtimeAbi=Math.max(runtimeAbi,23);
      }
      const physics = entry.physics ? compilePhysics(entry.physics,definition.physics.mode,`${id}: ${name}`,definition.physics) : undefined;
      const {encounter:outcomes,...base}=entry;
      const encounter=outcomes==null?null:typeof outcomes==='string'&&Object.hasOwn(encounterPools,outcomes)?encounterPools[outcomes]:
        encounterChoices(outcomes,sprites,`${sourceId}: ${name}`);
      if(encounter){
        if(entry.player!=null)throw Error('Do not randomize a player placement: '+name);
        for(const {sprite} of encounter)if(sprite)includeSprite(sprite);
        runtimeAbi=Math.max(runtimeAbi,28);
      }
      const type=entityTypes.get(entry.sprite);
      const rememberState=entry.rememberState??(entry.persistRemoval===true?true:type.rememberState??false);
      const rememberRemoval=entry.persistRemoval===true && entry.rememberState==null;
      entities.push({ ...base, components:components(entry.components), standardRespawn:entry.respawn?.mode==='default',
        respawn:respawnRule(entry.respawn??type.respawn,flags), persistence:rememberState?'sprite/'+name:null,
        ...(rememberState&&!rememberRemoval?{rememberRemoval:false}:{}), conditions:conditions(type,entry), name, animation, physics,
        ...(encounter?{encounter}:{}) });
    }
    for (const sound of [settings.music, settings.ambience].filter(Boolean)) {
      if (!Object.hasOwn(audio, sound)) throw Error(`Unknown room audio: ${sound}`);
    }
    for (const [index, placement] of (room.layers ?? []).entries()) {
      const layer=placementProperties(placement,authored?.script.layers?.get(placement.name));
      collision.push(Boolean(layer.collidable));
      const order = integer(layer.order ?? index, -10000, 10000, 'visual layer');
      const cells = new Map(), zone = new Map();
      const chunks = new Map();
      const chunkSize = Math.floor(256/size);
      for (const cell of layer.cells ?? []) {
        const [x,y,tileId,variant]=cell;
        const [originalX,originalY]=turns?cell.slice(4):[x,y];
        integer(x, 0, cols-1, 'tile x');
        integer(y, 0, rows-1, 'tile y');
        const tile = tiles[tileId];
        if (!tile) throw Error(`Unknown tile: ${tileId}`);
        if (cells.has(y * cols + x)) throw Error(`Duplicate tile in room ${id} at ${x}, ${y}`);
        cells.set(y * cols + x, cell);
        const selected=variant ?? ((originalX * 37 + originalY * 17) % tile.authoredVariants);
        if(!tile.variants[selected])throw Error(`Unknown variant for ${tileId}`);
        const clip=tile.variants[selected].map(rotateFrame);
        const definition=tile.variantPhysics[selected]??tile.physics;
        const shaped=clip.some(frame=>frame.collider?.length);
        const empty=clip.every(frame=>frame.collider?.[0]?.kind==='empty');
        const physics = layer.collidable && (!empty || tile.hosts[selected]) ? definition : { ...definition, mode: 'none' };
        const settings=tile.settings[selected]??project.tiles[tileId];
        const gates=conditions(layer,settings);
        let host=tile.hosts[selected];
        if(host&&turns){
          const turned=host+'/rotate'+turns;
          if(!sprites[turned]){
            const definition=sprites[host];
            sprites[turned]={...definition,clips:Object.fromEntries(Object.entries(definition.clips)
              .map(([name,clip])=>[name,{...clip,frames:clip.frames.map(rotateFrame)}]))};
            dependencies.set(turned,dependencies.get(host));
          }
          host=turned;
        }
        const dynamic = host || gates.length>0 || !['static','none'].includes(physics.mode);
        const bakedCell=!dynamic&&clip.length===1;
        const tileMark=roomTileSensing?{tile:tileId,mode:physics.mode}:null;
        const shapedSolid=bakedCell&&physics.mode==='static'&&shaped;
        if(!host&&(!bakedCell||shapedSolid))runtimeAbi=Math.max(runtimeAbi,tileColliderAbi(clip));
        if(tileMark&&bakedCell&&!shapedSolid){
          const cell=y*cols+x;
          if(!tileCells.has(cell))tileCells.set(cell,[]);
          tileCells.get(cell).push(tileMark);
        }
        if(host){
          includeSprite(host);
          entities.push({x:(x+.5)*size,y:(y+.5)*size,sprite:host,...(tileMark?{tileMark}:{}),
            persistence:settings.persistRemoval?`tile/${index}/${x}/${y}`:null,
            conditions:gates,layer:order,physics:physics.mode==='none'&&!tile.inert?{...physics,mode:'sensor'}:physics});
        }else if (bakedCell) {
          const col = Math.floor(x/chunkSize)*chunkSize, row = Math.floor(y/chunkSize)*chunkSize;
          const image = `layer/${index}/${col}/${row}`;
          if (!chunks.has(image)) {
            const w = Math.min(chunkSize,cols-col)*size, h = Math.min(chunkSize,rows-row)*size;
            chunks.set(image,{width:w,height:h,rgba:Buffer.alloc(w*h*4),x:col*size,y:row*size});
          }
          const chunk = chunks.get(image);
          blit(frames.get(clip[0].image),chunk,x*size-chunk.x,y*size-chunk.y);
        } else {
          for (const frame of clip) images.set(frame.image, frames.get(frame.image));
          entities.push({ x: (x+.5)*size, y:(y+.5)*size, tile: tileId, clip,...(tileMark?{tileMark}:{}),persistence:settings.persistRemoval?`tile/${index}/${x}/${y}`:null,
            conditions:gates, blocker:gates.length && physics.mode==='static'?y*cols+x:null,
            physics: !gates.length && physics.mode === 'static' && !shaped ? { ...physics, mode: 'none' } : physics, layer: order });
        }
        if (!gates.length && physics.mode === 'static' && !host) {
          blockers.add(y * cols + x);
          if(!shaped)zone.set(y * cols + x, physics);
          else if(bakedCell)solids.push({x:(x+.5)*size,y:(y+.5)*size,width:size,height:size,physics,
            collider:clip[0].collider,...(tileMark?{tileMark}:{})});
        }
      }
      for (const [image,chunk] of chunks) {
        images.set(image,chunk);
        baked.push({image,layer:order,x:chunk.x,y:chunk.y});
      }
      for (let y = 0; y < rows; y++) for (let x = 0; x < cols;) {
        const physics = zone.get(y * cols + x);
        if (!physics) { x++; continue; }
        let end = x + 1;
        while (end < cols && zone.get(y * cols + end) === physics) end++;
        solids.push({ x: (x + end)*size/2, y: (y+.5)*size, width: (end-x)*size, height:size, physics });
        x = end;
      }
    }
    const border = roomBorder(settings, view === 'top_down');
    if (!['closed','sides','open'].includes(border)) throw Error('Invalid room border');
    {
      const physics = props(undefined, 'static');
      for(const edge of ['left','right','up','down']){
        const side=edge==='left'||edge==='right';
        const initial=border==='closed'||border==='sides'&&side;
        const length=side?height:width, extra=side?size*8:0;
        const route=generated?undefined:mapRooms[id].exits[edge];
        const span=seamlessEdges.has(edge)?seamlessEdges.get(edge):route&&[0,0,length];
        const ranges=span?[
          ...(span[1]>0?[[-extra,span[1]]]:[]),
          ...(span[2]<length?[[span[2],length+extra]]:[]),
        ]:[[-extra,length+extra]];
        const wall=(start,end)=>{
          const middle=(start+end)/2, extent=end-start;
          return side?{x:edge==='left'?-size/2:width+size/2,y:middle,width:size,height:extent}
            :{x:middle,y:edge==='up'?-size/2:height+size/2,width:extent,height:size};
        };
        if(initial||scriptBorder)for(const [start,end] of ranges)
          solids.push({...wall(start,end),physics,...(scriptBorder?{border:side?1:2,disabled:!initial}:{})});
        if(span&&route.flag)solids.push({...wall(span[1],span[2]),physics,seamGate:[route.flag,route.when??true]});
      }
    }
    const ripple = bakeRoomShader(settings.shader,images);
    let shader;
    if(atmospherePresets.includes(settings.shader?.kind)){
      shader={kind:settings.shader.kind,strength:settings.shader.strength??55};
      bakeShaderPreset(shader.kind,images);
    }
    images.set('ui/font',font);
    if(font.layout||hudFonts.size)images.set('ui/font-fallback',builtinFont);
    for(const id of hudFonts)images.set('ui/font/'+id,await loadFont(id));
    if(defaultTextColor||(usesTextColor&&!['original','grayscale'].includes(colorProfile)))for(const [id,image] of [...images]){
      if(!id.startsWith('ui/font'))continue;
      const rgba=Buffer.from(image.rgba);
      for(let i=0;i<rgba.length;i+=4)rgba.fill(255,i,i+3);
      images.set(id.replace('ui/font','ui/font-mask'),{...image,rgba});
    }
    for(const [id,image] of itemIcons)images.set(id,image);
    const exits={};
    for(const [edge,exit] of Object.entries(generated?{}:roomExits.get(id))){
      if(!['left','right','up','down'].includes(edge)||!['fixed','save','crossing'].includes(exit.mode)
        || !exit.targets?.length || exit.targets.some(t=>!Object.hasOwn(project.rooms,t)))throw Error('Invalid exit in '+id);
      if(exit.flag && !Object.hasOwn(flags,exit.flag))throw Error('Unknown exit flag in '+id);
      exits[edge]={mode:exit.mode,targets:exit.targets,flag:exit.flag||null,when:exit.when??true,adjacent:exit.adjacent??false};
    }
    let playtestSpawn;
    if(!id.startsWith('@')&&room.playtestSpawn!=null){
      if(!Array.isArray(room.playtestSpawn)||room.playtestSpawn.length!==2)throw Error('Choose a room tile for the playtest spawn');
      playtestSpawn=[integer(room.playtestSpawn[0],0,cols-1,'playtest spawn column'),integer(room.playtestSpawn[1],0,rows-1,'playtest spawn row')];
    }
    roomAuthoring[id]={view,exits,collision,players:playerSlots,playtestSpawn,background:typeof previewBackground==='string'?previewBackground:undefined,backgroundImage:roomPreviewBackgrounds[id]??settings.backgroundImage,...(authored?.script.generation?{generation:authored.script.generation}:{})};
    const runtimeExits={...exits};
    for(const [edge,exit] of Object.entries(runtimeExits)){
      if(!seamlessEdges.has(edge))runtimeExits[edge]={...exit,crossThrough:true};
    }
    for(const [edge,seamSpan] of seamlessEdges){
      if(seamSpan)runtimeExits[edge]={...exits[edge],seamSpan};
      else delete runtimeExits[edge];
    }
    if(generated?.scroll)scrollArt.set(id,images);else atlases[id]=packArt(images);
    const layoutKey=roomLayoutKey({size,gravity,cols,rows,solids,entities,scriptHost});
    const neighbors=[...new Set(Object.values(runtimeExits).filter(exit=>exit.seamSpan).map(exit=>exit.targets[0]))];
    rooms[id] = { layoutKey, scriptHost, title: room.title ?? id, ripple, shader, hd:settings.shader?.kind==='hd'?(settings.shader.strength??35):0, exits:runtimeExits, cols, rows, width, height, size, baked, solids, entities, neighbors, seams:{},
      ...(tileCells.size?{tileCells}:{}),
      blockers: [...blockers], background: background(settings.background), music: settings.music,
      ambience: settings.ambience, group_camera:(settings.groupCamera??legacyCamera?.groupCamera)===true,
      groupCameraOverride:settings.groupCamera,
      ...(cameraZoom===1?{}:{cameraZoom}), ...(bottomInset?{cameraHeight:height-bottomInset*size}:{}), gravity, view, ySort };
  }
  for(const [id,generation] of stylePlan.roots){
    rooms[id].generation=generation;
    if(generation.kind==='roguelike'){
      const templates=new Set([id,...generation.candidates.flatMap(entry=>entry.rooms)]);
      for(const template of templates)rooms[template].portals??=roomPortals(rooms[template],sprites);
      roomAuthoring[id].portals=rooms[id].portals;
      continue;
    }
    const originals=generation.sections.map(section=>rooms[section]);
    const previews=originals.map(room=>({...room,baked:[...room.baked]}));
    const art=generation.sections.map(section=>new Map(scrollArt.get(section)));
    for(const [index,section] of generation.sections.entries()){
      const previous=(index+previews.length-1)%previews.length,next=(index+1)%previews.length;
      const room=originals[index],images=scrollArt.get(section);
      stitchScroll(room,previews[previous],previews[next],images,art[previous],art[next],generation.direction,frames);
      room.neighbors=[...new Set([generation.sections[previous],generation.sections[next]])].filter(id=>id!==section);
      room.layoutKey=roomLayoutKey(room);
      atlases[section]=packArt(images);
    }
  }
  const start = project.start ?? Object.keys(mapRooms)[0];
  if (!Object.hasOwn(rooms, start)) throw Error('Choose a valid starting room');
  if(Object.values(rooms).some(room=>room.entities.length>4096))
    runtimeAbi=Math.max(runtimeAbi,30); // Earlier players reject these rooms on load.
  const minimapMode=gameUnit?'off':project.minimap??'off';
  const minimap=generateMinimap(Object.fromEntries(Object.keys(mapRooms).map(id=>[id,rooms[id]])),start,gameUnit&&minimapMode==='off'?'world':minimapMode);
  if(minimap)minimap.mode=minimapMode;
  function thumbnail(frame) {
    const { width, height, rgba: data } = frames.get(frame.image);
    return encodePng(width, height, data);
  }
  const tilePreviews = Object.fromEntries(Object.entries(tiles).map(([id, tile]) =>
    [id, { mode: tile.physics.mode, authoredVariants:tile.authoredVariants, variantModes:tile.variants.map((_,index)=>tile.variantPhysics[index]?.mode??tile.physics.mode),
      variants: tile.variants.map(clip => thumbnail(clip[0])) }]));
  const spritePreviews = Object.fromEntries(Object.entries(sprites).filter(([id])=>!id.startsWith('@')).map(([id, sprite]) =>
    [id, thumbnail((sprite.clips[sprite.animation] ?? sprite.clips.default).frames[0])]));
  const coverArt=await compileCover(project.coverImage,project.coverCrop,read);
  const presetProgram=[...usedShaders].some(id=>id.startsWith('preset:'))
    ?await compileShader(await readFile(new URL('./shaders/presets.spv',import.meta.url))):null;
  const shaders=Object.fromEntries([...usedShaders].map(id=>[id,id.startsWith('preset:')?{...presetProgram,...allShaders[id]}:allShaders[id]]));
  if(displayMode==='ascii'){
    shaders['@display/ascii']={
      ...await compileShader(await readFile(new URL('./shaders/ascii.spv',import.meta.url))),
      title:'ASCII display',
    };
  }
  return { runtimeAbi, cameraDeadZoneY, colorProfile, displayMode, defaultTextColor, pixelUnits, colliderMass:usesColliderMass, carryPlayers, controls,items,menus,startupMenu,events:Object.keys(events),localization,minimap,saveId:project.saveId??project.name, name: project.name ?? 'GameWaffle game', shareable:project.shareable!==false, start, rooms, atlases, sprites, audio, globals, flags, camera,
    gameProgram:gameScript?.events,initialGlobals,collections,roomPreviewBackgrounds,roomAuthoring,
    shaders,
    shaderDefinitions:Object.fromEntries(Object.entries(allShaders).map(([id,{title,uniformSize,parameters}])=>[id,{title,uniformSize,parameters}])) ,
    coverArt,tilePreviews, spritePreviews, fontGlyphs:font.glyphs,fontLayout:font.layout, fontFallbackGlyphs:font.layout||namedFonts.size?builtinFont.glyphs:undefined,
    fonts:Object.fromEntries([...namedFonts].map(([id,font])=>[id,{layout:font.layout,glyphs:font.glyphs}])) };
}

if (process.argv[1] && import.meta.url === pathToFileURL(resolve(process.argv[1])).href) {
  const root = resolve(process.argv[2] ?? 'demo');
  const output = resolve(process.argv[3] ?? 'web-built/demo.waffle');
  const [flag,locale,...extra] = process.argv.slice(4);
  if (flag!==undefined && (flag!=='--locale' || !locale || extra.length)) throw Error('Use --locale followed by a language code');
  const bytes = pack(await compileProject(root),{locale});
  await mkdir(dirname(output), { recursive: true });
  await writeFile(output, bytes);
  console.log(`Built ${output} (${bytes.length} bytes)`);
}
