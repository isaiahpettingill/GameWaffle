<script>
  import {browserStudio} from "./browser-projects.js";
  import productIcon from '../packaging/gamewaffle.svg?inline';
  import {Network,Blocks,Images,Settings2,Play,DoorOpen as RoomIcon,Layers3,Search,SquareUserRound,Plus,Sparkles,Database,ExternalLink,Eye,EyeOff,FolderPlus,FileCode} from '@lucide/svelte';
  const viewIcons={world:Network,room:RoomIcon,actors:SquareUserRound,blocks:Blocks,assets:Images,shaders:Sparkles,resources:Database,game:Settings2};
  import {colorProfiles,displayModes} from '../src/display-profiles.mjs';
  import { buttons, platformGravity } from '../src/schema.mjs';
  import {roomSettingKeys} from '../src/room-script.mjs';
  import {initStatements} from '../src/init-properties.mjs';
  import {propertyAliases} from '../src/collections.mjs';
  import PagedList from './PagedList.svelte';
  import AssetLibrary from './AssetLibrary.svelte';
  import SidebarFolderTree from './SidebarFolderTree.svelte';
  import NewFolderDialog from './NewFolderDialog.svelte';
  import {editableArtFile,setMidiSoundFont,tileAssetTitle} from '../src/asset-types.mjs';
  import {resolveTileTag,tileTagName} from '../src/tile-tag.mjs';
  import {scriptJob} from './script-worker-client.js';
  let projectPath=$state(''),filter=$state(''),instanceFilter=$state('');
  import Sections from './Sections.svelte';
  import {draftFile} from './recovery.js';
  import { onMount, tick } from 'svelte';
  let debugging=$state(false);
  async function debugRoom(){
    if(!await finishScript())return;
    if(!dirty||await saveProject())debugging=true;
  }
  import Localization from './Localization.svelte';
  import ResourceDialog from './ResourceDialog.svelte';
  import {resourceTables} from '../src/resource-tables.mjs';
  import EntityTags from './EntityTags.svelte';
  let bitfontsPanel=$state();
  import Bitfonts from './Bitfonts.svelte';
  import Modal from './Modal.svelte';
  import ColliderEditor from './ColliderEditor.svelte';
  import CoverCrop from './CoverCrop.svelte';
  import {normalizeCoverCrop} from '../src/cover.mjs';
  import SearchSelect from './SearchSelect.svelte';
  import {resourceName} from '../src/resource-name.mjs';
  import {formatScript, locations, parseScript} from '../src/wafflescript.mjs';
  import ExportDialog from './ExportDialog.svelte';
  import { scriptNameError, staticScope, tileSizes } from '../src/script.mjs';
  import { encodeCbor } from '../src/cartridge.mjs';
  import {growSeamNeighbors} from '../src/room-geometry.mjs';
  import {updateRoomExit} from '../src/room-exits.mjs';
  import RoomMap from './RoomMap.svelte';
  import RoomGeneration from './RoomGeneration.svelte';
  import EncounterTables from './EncounterTables.svelte';
  import {roomStyles,starterRoom} from '../src/room-styles.mjs';
  import { instanceNames, newInstanceName, spriteDragType } from '../src/instances.mjs';

  let assemblyScript=$state(false);
  let project=$state(null), assets=$state([]), art=$state({}), tab=$state('room'), roomId=$state(''), spriteId=$state(''),
    scriptMode=$state('blocks'), scriptStatus=$state(''), tileId=$state(''), layerIndex=$state(0), assetKind=$state('sprite'), scriptDirty=$state(false),
    dirty=$state(false), busy=$state(false), error=$state(''), status=$state('Opening project…'), newId=$state(''),
    newSource=$state('');
  let importFile=$state.raw(null), filePicker=$state(), assetError=$state('');
  let roomOperation=$state(''), newRoomName=$state(''), newRoomView=$state('platformer');
  let pendingTileSize=$state(null), editingColliders=$state.raw(null);
  const colliderTarget=$derived(editingColliders && project?.[editingColliders.kind]?.[editingColliders.id]);
  const tileSets=$derived(groupTiles(project?.tiles??{}));
  let tileArt=$state.raw({}), spriteArt=$state.raw({}), previewModes=$state.raw({}), authoredVariants=$state.raw({});
  let spriteSizes=$state.raw({});
  let historyVersion=$state(0), selectedEntity=$state(-1), roomPanel=$state('layers');
  let hiddenLayers=$state.raw(new Set());
  let scriptPanel=$state(),assetLibrary=$state(),projectTimer,projectWrite;
  let shaderTarget=$state.raw(null),shaderSession=0;
  const shaderDrafts=new Map();
  let savedProject='',currentProject='',currentIndex={},savedManifest=$state.raw({});
  let snapshotTail=Promise.resolve(),snapshotFailed=false,editGeneration=0,settledGeneration=0;
  function setSaved(snapshot,index){savedProject=snapshot;savedManifest=index;}
  async function setSavedValue(value){
    const {snapshot,index}=await scriptJob('snapshot',{value:$state.snapshot(value)});
    setSaved(snapshot,index);
  }
  async function patchSaved(changes){
    // A project save can finish during a script save; apply the patch to the
    // newest confirmed baseline, never to a stale snapshot.
    let baseline,result;
    do{
      baseline=savedProject;
      result=await scriptJob('patch-project',{snapshot:baseline,changes});
    }while(baseline!==savedProject);
    setSaved(result.snapshot,result.index);
  }
  let previewEntries=new Map(), previewImages=new Map(), previewKey;
  const previewImage=url=>previewImages.get(url);
  const undo=[],redo=[];
  const draft=draftFile('project',message=>error=message);
  let recovery=$state.raw(null);
  let placementSprite=$state(''), mapTool=$state('select'), addForm=$state(false);
  let revision=-1, checking=false;
  let sourceError=$state(''), scriptBlocker=$state('');
  let building=$state(false), assetWarnings=$state([]),detailsLoaded=false;
  $effect(()=>{if(!scriptDirty)scriptBlocker='';});
  let backgroundPicker=$state(), importingBackground=$state(false), roomBackgrounds=$state({});
  let coverPicker=$state(), coverEdit=$state.raw(null), coverCrop=$state(normalizeCoverCrop());
  let coverUpload=$state.raw(null), coverReady=$state(false), coverSaving=$state(false), coverError=$state(''), coverPreview=$state('');
  let room=$derived(project?.rooms[roomId]), roomBackground=$derived(roomAuthoring[roomId]?.backgroundImage??roomBackgrounds[roomId]??room?.backgroundImage), layer=$derived(room?.layers?.[layerIndex]);
  let sprite=$derived(project?.sprites?.[spriteId]), tile=$derived(project?.tiles?.[tileId]);
  let artFiles=$derived(assets.filter(file=>/\.(ase|aseprite|png)$/i.test(file)));
  let backgroundFiles=$derived(assets.filter(file=>/\.(ase|aseprite|png|jpe?g)$/i.test(file)&&!art[file]?.error));
  let nameDialog=$state.raw(null),newName=$state(''),resourceDialog=$state.raw(null);
  let nameError=$state(''),creatingName=$state(false);
  let scriptPanelModule=$state.raw(null),mobilePane=$state('Editor'),sidebarSelection=$state(null);
  const tabs=[['world','World'],['room','Room'],['actors','Entities'],['blocks','Code'],['assets','Assets'],['shaders','Shaders'],['resources','Resources'],['game','Game']];

  const historyStatus=$derived.by(()=>{
    const revision=historyVersion;
    return { revision, undo:undo.at(-1)?.label, redo:redo.at(-1)?.label };
  });
  const sortedLayers=$derived((room?.layers ?? []).map((layer,index)=>({layer,index,order:layer.order??index}))
    .sort((a,b)=>b.order-a.order || b.index-a.index));
  let roomAuthoring=$state.raw({});
  const roomView=$derived(roomAuthoring[roomId]?.view??room?.view??(Math.abs(room?.gravity??platformGravity)<.01?'top_down':'platformer'));
  const actor=$derived(room?.entities[selectedEntity]);
  const exportName=$derived((project?.name??'game').toLowerCase().replace(/[^a-z0-9]+/g,'-') || 'game');

  let exportDialog, fileMenu;
  const localization=$derived(resourceTables(project?.localization,gameScript?.declarations?.resources));
  const textEntries=$derived(localization.tables[localization.locale]??{});
  const textKeys=$derived(Object.keys(textEntries).sort());
  const gameControls=$derived(gameScript?.declarations?.controls??project?.controls??{});
  const gameMenus=$derived(gameScript?.declarations?.menus??project?.menus??{});
  const entityTagLabels=$derived({
    ...Object.fromEntries([...Object.values(project?.sprites??{}).flatMap(type=>type.components??[]),
      ...Object.values(project?.rooms??{}).flatMap(room=>(room.entities??[]).flatMap(entity=>entity.components??[]))].map(id=>[id,id])),
    ...project?.components,
  });
  function resolveEntityTag(label){
    const existing=Object.keys(entityTagLabels).find(id=>entityTagLabels[id].toLowerCase()===label.toLowerCase());
    if(existing)return existing;
    const id=resourceName(label,'tag',[entityTagLabels,{transform:1,sprite:1,body:1,player:1,health:1,script:1}]);
    (project.components??={})[id]=label;
    return id;
  }
  let shaderDefinitions=$state.raw({});
  let moduleTypes=$state.raw({}), gameScript=$state.raw(null), gameCode=$state(false), codeTile=$state(''), codeSpriteId=$state('');
  let modules=$state([]),codeModule=$state('');
  const codeSprite=$derived(project?.sprites?.[codeSpriteId]);
  const activeTileCode=$derived(!gameCode&&Boolean(codeTile));
  const gameFlags=$derived({...project?.flags,...gameScript?.declarations?.flags});
  const gameGlobals=$derived({...project?.variables,...gameScript?.declarations?.globals});
  const gameEvents=$derived({...project?.events,...gameScript?.declarations?.events});
  const blockReferences=$derived({
    pixelUnits:project?.physicsUnits==='pixels',
    createResource:openResourceDialog,
    editResource:openResourceEdit,
    resourceText:textEntries,
    names:[...new Set(Object.values(project?.rooms??{}).flatMap(room=>instanceNames(room.entities??[])))].sort(),
    componentsLabels:entityTagLabels,
    spritesLabels:Object.fromEntries(Object.entries(project?.sprites??{}).map(([id,sprite])=>[id,sprite.title??id])),
    itemsLabels:Object.fromEntries(Object.entries(project?.items??{}).map(([id,item])=>[id,item.label?.startsWith('text.')?textEntries[item.label.slice(5)]??id:item.label??id])),
    components:[...new Set(['transform','sprite','body','player','health','script',...Object.keys(entityTagLabels)])].sort(),
    globals:gameGlobals,manifestGlobals:project?.variables,manifestFlags:project?.flags,
    fieldsLabels:project?.entityFields,variableLabels:project?.variableLabels,
    rooms:Object.keys(project?.rooms??{}),
    tiles:Object.keys(project?.tiles??{}),
    tileLabels:Object.fromEntries(Object.entries(project?.tiles??{}).map(([id,tile])=>[id,tile.title??tile.tag??id])),
    sounds:Object.keys(project?.audio??{}),
    shaders:shaderDefinitions,
    backgrounds:backgroundFiles,
    backgroundsLabels:Object.fromEntries(backgroundFiles.map(file=>[file,file.split('/').at(-1)])),
    v3:project?.scriptRuntime==='v3',moduleTypes,collections:{...gameScript?.collections,types:{...gameScript?.collections?.types,...moduleTypes},inventories:{...gameScript?.collections?.inventories,...Object.fromEntries(Object.keys(moduleTypes).map(id=>[id,[id]]))}},
    propertyAliases:propertyAliases(gameGlobals,gameFlags,project?.items),
    events:Object.keys(gameEvents),eventsLabels:gameEvents,gameConstants:gameScript?.constants??{},
    fonts:['builtin',...Object.keys(project?.bitfonts??{})],
    fontsLabels:{builtin:'Built-in',...Object.fromEntries(Object.entries(project?.bitfonts??{}).map(([id,font])=>[id,font.name??id]))},
    flags:Object.keys(gameFlags),
  });
  const codeRoomId=$derived(!codeSpriteId?roomId:'');
  const codeRoom=$derived(project?.rooms[codeRoomId]);
  const activeRoomCode=$derived(!gameCode&&!activeTileCode&&Boolean(codeRoom));
  const roomScripts=$derived(Object.entries(project?.rooms??{}).map(([id,room])=>({id,title:room.title??id})));
  const tileScripts=$derived(Object.entries(project?.tiles??{}).map(([id,tile])=>({id,title:tile.title??tileLabel(id)})));
  const entityScripts=$derived(Object.entries(project?.sprites??{}).map(([id,sprite])=>({id,title:sprite.title??id})));
  const authoringView=$derived(tab==='room'||tab==='blocks');
  const hasInspector=$derived(tab==='room'||(tab==='assets'&&assetKind==='tile'));

  function askName(kind,query,register,select,rename=false){
    newName=query.slice(0,100);
    nameError='';
    nameDialog={kind,register,select,rename};
  }
  function openResourceDialog(suggestedName='',select){
    resourceDialog={suggestedName,select};
  }
  function openResourceEdit(key){
    if(!Object.hasOwn(textEntries,key))return;
    const values=Object.fromEntries(Object.entries(localization.tables).map(([locale,table])=>[locale,
      Object.hasOwn(table,key)?table[key]:undefined]));
    resourceDialog={entry:{key,values}};
  }
  async function addTextResource(name,text){
    const locale=localization.locale||'en';
    const key=resourceName(name,'text',[textEntries]);
    const tables=project.localization?.tables;
    project.localization={locale,tables:{...tables,[locale]:{...tables?.[locale],[key]:text}}};
    mark('resource '+key);
    const {select}=resourceDialog;
    resourceDialog=null;
    await tick();
    select?.(key);
  }
  function editTextResource(changes){
    const {key}=resourceDialog.entry;
    const locale=localization.locale;
    const tables={...project.localization?.tables};
    tables[locale]??={};
    for(const [language,text] of Object.entries(changes))tables[language]={...tables[language],[key]:text};
    project.localization={locale,tables};
    mark('edit resource '+key);
    resourceDialog=null;
  }
  function newEvent(query='',select){
    askName('event',query,async title=>{
      const id=resourceName(title,'event',[gameEvents]);
      return defineInGame('events',id,title);
    },select);
  }
  async function defineInGame(group,id,value){
    if(dirty&&!await saveProject())throw Error('Save the project before adding a declaration');
    let unit=await request('./api/game-script');
    const definition={declarations:{[group]:{[id]:value}}};
    unit.declarations??={};
    (unit.declarations[group]??={})[id]=value;
    if(unit.source!=null){
      const source=formatScript(definition)+'\n'+unit.source;
      unit={...unit,...parseScript(source),source};
    }
    const result=await request('./api/game-script','PUT',unit);
    recordFile(result.edit,'declaration of '+id);
    saveScript('game',false,true,unit);
    return id;
  }
  async function registerScriptField(scope,name,choices){
    const reason=scriptNameError(name);
    if(reason)throw Error(reason+'.');
    const local=scope.startsWith('local')||staticScope(scope);
    const values=scope==='flag'?gameFlags:local?null:gameGlobals;
    if(choices.includes(name)||Object.hasOwn(values??{},name))
      throw Error(JSON.stringify(name)+(local?' is already used in this script for that type.':' is already used for a Game declaration.'));
    if(local)return name;
    if(scope==='flag')await defineInGame('flags',name,false);
    else await defineInGame('globals',name,scope.endsWith('_real')?{real:0}:scope.endsWith('_bool')?false:scope.endsWith('_string')?'':0);
    return name;
  }
  function newScriptField(scope,query,choices,select){
    const kind=scope==='flag'?'flag':scope.startsWith('global')?'variable':'field';
    askName(kind,query,name=>registerScriptField(scope,name,choices),select);
  }
  async function submitName(){
    if(creatingName)return;
    nameError='';
    if(!newName.trim()){nameError='Enter a name.';return;}
    const {register,select}=nameDialog;
    creatingName=true;
    try{
      const id=await register(newName);
      nameDialog=null;
      if(select){await tick();select(id);}
    }catch(err){nameError=err.message;}finally{creatingName=false;}
  }

  function openExport() {
    fileMenu.open=false;
    exportDialog.open();
  }
  async function saveEdits() {
    if (busy||building) return false;
    return await finishScript() && (!dirty || await saveProject());
  }
  async function prepareExport(){
    if(!await saveEdits())throw Error(scriptBlocker||error||'Wait for Studio to finish the current edit.');
    return true;
  }

  let updatesOpen=$state(false),releases=$state([]),checkingUpdates=$state(false);
  const components=[['studio','Studio'],['runtime','Desktop runtime']];
  async function checkReleases(){
    if(checkingUpdates)return;
    checkingUpdates=true;error='';
    try{
      releases=await Promise.all(components.map(async ([component,label])=>({
        component,label,...await request('./api/update','POST',{component})
      })));
    }catch(err){error=err.message;}finally{checkingUpdates=false;}
  }
  async function installRelease(release){
    busy=true;error='';
    try{
      const info=await request('./api/update','POST',{component:release.component,install:true});
      releases=releases.map(r=>r.component!==release.component?r:{...r,available:false,installed:info.tag});
      status=release.component==='studio'?'Restart Studio to finish the update':'Runtime installed';
    }catch(err){error=err.message;}finally{busy=false;}
  }
  async function request(path, method='GET', data) {
    const response=await fetch(path,{method,headers:data ? {'Content-Type':'application/json'} : {},body:data ? (typeof data==='string'?data:JSON.stringify(data)) : undefined});
    let result;
    if(path==='./api/project'||path.startsWith('./api/room-copy/')){
      const bytes=await response.arrayBuffer();
      result=await scriptJob('json',{bytes},[bytes]);
    }else result=await response.json();
    if(!response.ok)throw Error(result.error ?? 'Request failed');
    return result;
  }
  async function refreshModules(){
    const names=await request('./api/modules');
    if(Array.isArray(names))modules=names.toSorted();
    if(codeModule&&!modules.includes(codeModule)){
      codeModule='';
      if(sidebarSelection?.kind==='module')sidebarSelection=null;
    }
  }
  function newModule(){
    askName('module','',async label=>{
      if(!await finishScript())throw Error(scriptBlocker||'Save the current script before creating a module.');
      await refreshModules();
      const name=resourceName(label,'module',[Object.fromEntries(modules.map(value=>[value,true]))]);
      const {edit}=await request('./api/module/'+encodeURIComponent(name),'PUT',{events:{}});
      recordFile(edit,'creation of '+name);
      modules=[...modules,name].toSorted();
      return name;
    },openModule);
  }
  async function openModule(id){
    if(!modules.includes(id)||codeModule!==id&&!await finishScript(id))return false;
    codeModule=id;sidebarSelection={kind:'module',id};
    openTab('blocks');
    return true;
  }
  let previewVersion=0;
  async function updatePreviews(key, pending) {
    const version=++previewVersion;
    const response=await (pending??fetch('./api/thumbnails',{cache:'no-store'}));
    if(!response.ok)throw Error('Could not open project preview');
    const bytes=await response.arrayBuffer();
    const {previews:next,hashes}=await scriptJob('previews',{bytes},[bytes]);
    let tiles=next.tilePreviews??{};
    if(project && await scriptJob('tiles-changed',{tiles:$state.snapshot(project.tiles),baseline:savedManifest.tiles})){
      const r=await fetch('./api/tile-previews',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({tiles:project.tiles??{},size:project.tileSize??24,assetInfo:project.assetInfo})});
      if(!r.ok)throw Error((await r.json()).error);
      const bytes=await r.arrayBuffer();
      const decoded=await scriptJob('previews',{bytes,tilesOnly:true},[bytes]);
      tiles=decoded.previews;Object.assign(hashes,decoded.hashes);
    }
    if(version!==previewVersion)return;
    const entries=new Map(), created=[];
    function png(id,bytes){
      let entry=previewEntries.get(id);
      if(!entry||entry.hash!==hashes[id]){
        const url=URL.createObjectURL(new Blob([bytes],{type:'image/png'})), image=new Image();
        image.src=url;
        entry={hash:hashes[id],url,image};
        created.push(entry);
      }
      entries.set(id,entry);
      return entry.url;
    }
    const nextTiles=Object.fromEntries(Object.entries(tiles).map(([id,data])=>
      [id,data.variants.map((bytes,index)=>png('tile/'+id+'/'+index,bytes))]));
    const nextModes=Object.fromEntries(Object.entries(tiles).map(([id,data])=>[id,data.variantModes??data.variants.map(()=>data.mode)]));
    const nextCounts=Object.fromEntries(Object.entries(tiles).map(([id,data])=>[id,data.authoredVariants??data.variants.length]));
    const nextSprites=Object.fromEntries(Object.entries(next.spritePreviews??{}).map(([id,bytes])=>[id,png('sprite/'+id,bytes)]));
    const nextCover=next.coverArt?png('cover',next.coverArt):'';
    await Promise.allSettled(created.map(({image})=>image.decode()));
    if(version!==previewVersion){
      for(const {url} of created)URL.revokeObjectURL(url);
      return;
    }
    const retired=[];
    for(const [id,entry] of previewEntries)if(entries.get(id)!==entry)retired.push(entry.url);
    previewEntries=entries;
    previewImages=new Map([...entries.values()].map(({url,image})=>[url,image]));
    previewKey=key;
    if(JSON.stringify(tileArt)!==JSON.stringify(nextTiles))tileArt=nextTiles;
    if(JSON.stringify(previewModes)!==JSON.stringify(nextModes))previewModes=nextModes;
    if(JSON.stringify(authoredVariants)!==JSON.stringify(nextCounts))authoredVariants=nextCounts;
    if(JSON.stringify(spriteArt)!==JSON.stringify(nextSprites))spriteArt=nextSprites;
    if(JSON.stringify(spriteSizes)!==JSON.stringify(next.spriteSizes??{}))spriteSizes=next.spriteSizes??{};
    coverPreview=nextCover;
    await tick();
    for(const url of retired)URL.revokeObjectURL(url);
  }
  function afterPaint(){
    return new Promise(resolve=>requestAnimationFrame(()=>setTimeout(resolve,0)));
  }
  async function load() {
    try{
      const response=await fetch('./api/project?manifest=1');
      const bytes=await response.arrayBuffer();
      const {value,snapshot,index}=await scriptJob('manifest',{bytes},[bytes]);
      if(!response.ok)throw Error(value.error??'Project unavailable');
      projectPath=value.path;project=value.project;building=Boolean(value.building);assemblyScript=Boolean(value.assemblyScript);
      currentProject=snapshot;currentIndex=index;setSaved(snapshot,index);
      roomId=project.start ?? Object.keys(project.rooms)[0];
      spriteId=Object.keys(project.sprites ?? {})[0] ?? '';
      codeSpriteId=spriteId;
      placementSprite=spriteId;
      tileId=Object.keys(project.tiles ?? {})[0] ?? '';
      layerIndex=chooseInitialLayer(project.rooms[roomId]);
      status=building?'Building playtest…':'Loading assets…';
      await afterPaint();
      const detailsRequest=request('./api/project');
      const recovered=draft.read().catch(err=>{error='Recovery: '+err.message;return null;});
      const previews=value.previewKey?fetch('./api/thumbnails',{cache:'no-store'}).catch(()=>null):null;
      const [details,draftValue]=await Promise.all([detailsRequest,recovered]);
      recovery=draftValue;
      if(recovery===savedProject){recovery=null;await draft.write(null);}
      gameScript=details.gameScript;moduleTypes=details.moduleTypes??{};shaderDefinitions=details.shaderDefinitions??{};roomBackgrounds=details.roomBackgrounds??{};
      roomAuthoring=details.roomAuthoring??{};assets=details.assets??[];art=details.art??{};revision=details.revision;
      assetWarnings=details.assetWarnings??[];
      const wasBuilding=building;
      building=Boolean(details.building);
      detailsLoaded=true;
      if(wasBuilding&&!building&&dirty)projectTimer=setTimeout(saveProject,800);
      if(!recovery)importNewTags();
      if(details.previewKey)await updatePreviews(details.previewKey,details.previewKey===value.previewKey?await previews:null);
      status=building?'Building playtest…':dirty?'Unsaved project':'Ready';
      refreshModules().catch(err=>{error='Modules: '+err.message;});
    }catch(err){
      error=err.message;
      status=project?'Could not load project details':'Project unavailable';
      detailsLoaded=true;
      if(project)revision=-1;
    }
  }
  onMount(()=>{
    load();
    let stopped=false,monitor;
    async function monitorAssets(){
      await checkAssets();
      if(!stopped)monitor=setTimeout(monitorAssets,(building||!detailsLoaded)?80:1600);
    }
    monitor=setTimeout(monitorAssets,80);
    return ()=>{
      stopped=true;clearTimeout(projectTimer);clearTimeout(monitor);previewVersion++;
      for(const {url} of previewEntries.values())URL.revokeObjectURL(url);
    };
  });
  async function checkAssets(){
    if(!project||!detailsLoaded||busy||checking)return;
    checking=true;
    try{
      const state=await request('./api/status');
      sourceError=state.sourceError;
      assetWarnings=state.assetWarnings??[];
      const wasBuilding=building;
      building=Boolean(state.building);
      if(wasBuilding&&!building){
        status=sourceError?'Playtest build failed':dirty?'Unsaved project':'Ready';
        if(dirty)projectTimer=setTimeout(saveProject,800);
      }
      if(state.previewKey&&state.previewKey!==previewKey)await updatePreviews(state.previewKey);
      if(state.revision!==revision){
        const current=await request('./api/project');
        if(busy)return;
        if(revision===-1){gameScript=current.gameScript;moduleTypes=current.moduleTypes??{};}
        if(JSON.stringify(assets)!==JSON.stringify(current.assets))assets=current.assets;
        if(JSON.stringify(art)!==JSON.stringify(current.art)){
          const previousArt=art;
          art=current.art;
          if(!recovery)importNewTags(previousArt);
        }
        if(JSON.stringify(shaderDefinitions)!==JSON.stringify(current.shaderDefinitions))shaderDefinitions=current.shaderDefinitions??{};
        if(JSON.stringify(roomBackgrounds)!==JSON.stringify(current.roomBackgrounds))roomBackgrounds=current.roomBackgrounds;
        roomAuthoring=current.roomAuthoring;
        if(current.previewKey&&current.previewKey!==previewKey)await updatePreviews(current.previewKey);
        revision=current.revision;
      }
    }catch(err){sourceError=err.message;}finally{checking=false;}
  }
  function mark(label){
    updateDirty(label);
  }
  function refreshDirty(){
    if(settledGeneration!==editGeneration)return;
    dirty=currentProject!==savedProject||snapshotFailed;
    status=building?'Building playtest…':dirty?'Unsaved project':'Ready';
    if(!snapshotFailed)draft.write(dirty?currentProject:null);
    clearTimeout(projectTimer);
    if(dirty)projectTimer=setTimeout(saveProject,800);
  }
  function updateDirty(label='project edit',record=true){
    // Capture the reactive state at the edit boundary. Serialization and
    // equality checks happen in the worker; the UI only records the edit order.
    const generation=++editGeneration;
    dirty=true;status=building?'Building playtest…':'Unsaved project';
    const entry=record?{snapshot:null,label}:null;
    if(entry)undo.push(entry);
    historyVersion++;
    const task=scriptJob('snapshot',{value:$state.snapshot(project)}).then(result=>({result}),failure=>({failure}));
    snapshotTail=snapshotTail.then(async()=>{
      const {result,failure}=await task;
      if(failure){
        snapshotFailed=true;error='Project snapshot: '+failure.message;
        if(entry){const index=undo.indexOf(entry);if(index>=0)undo.splice(index,1);}
      }else{
        snapshotFailed=false;
        if(entry){
          if(result.snapshot!==currentProject){entry.snapshot=currentProject;redo.length=0;if(undo.length>50)undo.splice(0,undo.length-50);}
          else{const index=undo.indexOf(entry);if(index>=0)undo.splice(index,1);}
        }
        currentProject=result.snapshot;currentIndex=result.index;
      }
      settledGeneration=generation;historyVersion++;
      if(generation===editGeneration)refreshDirty();
    });
    clearTimeout(projectTimer);projectTimer=setTimeout(saveProject,800);
    return snapshotTail;
  }
  function replaceRoom(next,label='edit to '+(room.title??roomId),growth){
    if(busy)return;
    if(growth)for(const [id,neighbor] of growSeamNeighbors(project.rooms,roomId,project.tileSize??24,growth,roomAuthoring))project.rooms[id]=neighbor;
    project.rooms[roomId]=next;
    updateDirty(label);
  }
  async function applyProject(serialized,record){
    await snapshotTail;
    const previousTiles=currentIndex.tiles;
    const previousLayerCount=room?.layers?.length;
    const {value,index}=await scriptJob('restore-project',{snapshot:serialized});
    project=value;
    if(!project.rooms[roomId]){
      roomId=project.start??Object.keys(project.rooms)[0];
      hiddenLayers=new Set();
    }else if(project.rooms[roomId].layers?.length!==previousLayerCount)hiddenLayers=new Set();
    if(sidebarSelection?.kind==='room'&&!project.rooms[sidebarSelection.id])sidebarSelection=null;
    if(!project.sprites?.[spriteId])spriteId=Object.keys(project.sprites??{})[0]??'';
    if(codeSpriteId&&!project.sprites?.[codeSpriteId])codeSpriteId='';
    if(!project.tiles?.[tileId])tileId=Object.keys(project.tiles??{})[0]??'';
    layerIndex=chooseInitialLayer(project.rooms[roomId]);
    placementSprite=spriteId;selectedEntity=-1;
    await updateDirty('recovered edits',record);
    if(index.tiles!==previousTiles)updatePreviews().catch(err=>error=err.message);
  }
  function editRoom(change,label){
    const next=$state.snapshot(room);
    change(next);
    replaceRoom(next,label);
  }
  async function placeRoomPlayer(id,placement,slot,index){
    if(busy)return;
    busy=true;
    try{
      if(!await finishScript()||!await saveProject())return;
      const name=index==null?undefined:instanceNames(project.rooms[id].entities)[index];
      const result=await request('./api/room-player/'+encodeURIComponent(id),'POST',{slot,placement,index,name});
      project.rooms[id]=result.room;
      await setSavedValue(project);
      roomAuthoring=result.roomAuthoring;
      recordFile(result.edit,(index==null?'place player ':'assign player ')+slot+' in '+(result.room.title??id));
      await updateDirty(undefined,false);
      if(roomId===id)selectedEntity=index??result.room.entities.length-1;
      scriptVersion++;
      status=index==null?'Player '+slot+' placed':slot?'Player '+slot+' assigned':'Player slot cleared';
    }catch(err){error=err.message;}finally{busy=false;}
  }
  function recordFile(id,label='file edit'){
    if(!id)return;
    undo.push({id,label});if(undo.length>50)undo.shift();redo.length=0;historyVersion++;
  }
  let scriptVersion=$state(0);
  async function restoreEdit(back){
    if(busy||scriptDirty)return;
    await snapshotTail;
    if(snapshotFailed||busy||scriptDirty)return;
    const active=back?undo:redo;
    if(!active.length)return;
    const entry=active.at(-1);
    if(entry.id){
      if(!await saveProject())return;
      busy=true;error='';
      try{
        const restored=await request('./api/file-history','POST',{id:entry.id,back});
        active.pop();(back?redo:undo).push(entry);historyVersion++;
        await refreshModules();
        scriptVersion++;
        const latest=await request('./api/project');
        if(restored.manifestChanged){
          await setSavedValue(latest.project);
          await applyProject(savedProject,false);
          gameScript=latest.gameScript;moduleTypes=latest.moduleTypes??{};
          roomBackgrounds=latest.roomBackgrounds??{};
        }
        roomAuthoring=latest.roomAuthoring;
        shaderDefinitions=latest.shaderDefinitions??{};
        assets=latest.assets;art=latest.art;revision=latest.revision;await updatePreviews(latest.previewKey);
      }catch(e){error=e.message;}finally{busy=false;}
      return;
    }
    busy=true;
    const currentProjectBeforeUndo=currentProject;
    try{
      await applyProject(entry.snapshot,false);
      (back?redo:undo).push({snapshot:currentProjectBeforeUndo,label:entry.label});
      active.pop();historyVersion++;
    }catch(err){error=err.message;}finally{busy=false;}
  }
  function setRoom(key,value){
    const names={title:'rename of ',backgroundImage:'background image in ',groupCamera:'camera target in ',cameraZoom:'camera zoom in '};
    editRoom(next=>{if(value==='')delete next[key];else next[key]=value;},
      (names[key]??'settings in ')+(room.title??roomId));
  }
  async function setRoomBackground(id,path){
    if(!await finishScript()||!await saveProject())return;
    const endpoint='./api/room-script/'+encodeURIComponent(id);
    const unit=await request(endpoint);
    const parsed=unit.source!=null?parseScript(unit.source):null;
    const init=unit.events.init??=[];
    const existing=initStatements(unit).findLast(block=>block.op==='set_room_background_image');
    const group=init[0]?.op==='init_properties'?init[0]:null;
    const block=existing?{...existing,image:path}:{op:'set_room_background_image',image:path,scroll:1};
    if(existing)Object.assign(existing,block);else (group?.body??init).push(block);
    if(parsed){
      const snippet=formatScript({events:{init:[block]}});
      const source=unit.source,command=snippet.split('\n')[1];
      const oldCommands=parsed.events.init;
      const old=locations.get(initStatements(parsed).findLast(row=>row.op==='set_room_background_image'));
      if(old)unit.source=source.slice(0,old.from)+command.trimStart()+source.slice(old.to);
      else if(group){
        const {to}=locations.get(oldCommands[0]);
        const at=source.lastIndexOf('\n',to-1)+1;
        unit.source=source.slice(0,at)+'  '+command+'\n'+source.slice(at);
      }
      else if(oldCommands){
        const last=locations.get(oldCommands.at(-1));
        const from=last?source.indexOf('\n',last.to)+1:/^\s*on[ \t]+init\b[^\n]*\n/m.exec(source)?.index;
        const at=last?from:source.indexOf('\n',from)+1;
        unit.source=source.slice(0,at)+command+'\n'+source.slice(at);
      }else unit.source=source.trimEnd()+'\n\n'+snippet;
    }
    const result=await request(endpoint,'PUT',unit);
    recordFile(result.edit,'background image in '+id);
    saveScript(id,true,false,unit,false);
    const current=await request('./api/project');
    roomBackgrounds=current.roomBackgrounds;
    roomAuthoring=current.roomAuthoring;
    await updatePreviews(current.previewKey);
  }

  async function importBackground(input){
    const file=input.files[0], id=roomId;
    input.value='';
    if(!file||importingBackground||busy)return;
    importingBackground=true;error='';
    try{
      const response=await fetch('./api/import?kind=background&name='+encodeURIComponent(file.name),{method:'POST',body:file});
      const result=await response.json();
      if(!response.ok)throw Error(result.error);
      recordFile(result.edit,'import of '+file.name);
      const current=await request('./api/project');
      assets=current.assets;art=current.art;
      if(project.rooms[id])await setRoomBackground(id,result.path);
    }catch(err){error=err.message;}finally{importingBackground=false;}
  }
  function chooseCover(input){
    const file=input.files[0];
    input.value='';
    if(file&&!busy)openCover({file});
  }
  function openCover(source){
    coverCrop=normalizeCoverCrop(source.path?project.coverCrop:undefined);
    coverUpload=null;coverReady=false;coverError='';coverEdit=source;
  }
  async function saveCover(){
    if(!coverReady||coverSaving)return;
    coverSaving=true;coverError='';
    try{
      const crop=$state.snapshot(coverCrop);
      if(coverEdit.file){
        const name=coverEdit.file.name.replace(/\.[^.]+$/,'').trim().slice(0,100)||'Cover art';
        await uploadLibraryAsset({kind:'cover',filename:coverUpload.name,name,coverCrop:crop,
          data:new Uint8Array(await coverUpload.arrayBuffer())});
      }else{
        project.coverCrop=crop;
        mark('cover crop');
        if(!await saveProject())throw Error(error||'Could not save the cover crop');
        await checkAssets();
      }
      coverEdit=null;
    }catch(err){coverError=err.message;}finally{coverSaving=false;}
  }
  function removeCover(){
    delete project.coverImage;
    delete project.coverCrop;
    mark('cover removal');
  }
  function chooseLayer(index){
    layerIndex=index;
    roomPanel='layers';
  }
  function toggleLayer(index){
    const next=new Set(hiddenLayers);
    if(!next.delete(index))next.add(index);
    hiddenLayers=next;
  }
  function changeLayer(key,value){
    if(key==='name' && !value.trim())return;
    editRoom(next=>{next.layers[layerIndex][key]=value;});
  }
  function moveLayer(direction){
    const index=sortedLayers.findIndex(entry=>entry.index===layerIndex);
    const neighbor=sortedLayers[index+direction];
    if(!neighbor)return;
    editRoom(next=>{
      if(neighbor.order===sortedLayers[index].order){
        const order=sortedLayers.map(item=>item.index);
        [order[index],order[index+direction]]=[order[index+direction],order[index]];
        const high=sortedLayers[0].order;
        const anchor=Math.max(-10000,high-order.length+1);
        order.reverse().forEach((layer,i)=>{next.layers[layer].order=anchor+i;});
      }else{
        next.layers[layerIndex].order=neighbor.order;
        next.layers[neighbor.index].order=sortedLayers[index].order;
      }
    });
  }
  function removeLayer(){
    if(room.layers.length<2)return;
    editRoom(next=>next.layers.splice(layerIndex,1),'removal of '+layer.name);
    hiddenLayers=new Set([...hiddenLayers].filter(index=>index!==layerIndex)
      .map(index=>index>layerIndex?index-1:index));
    layerIndex=Math.min(layerIndex,room.layers.length-1);
    roomOperation='';
  }
  function changeActor(key,value){
    if(!actor)return;
    const maximum=(key==='x'?room.cols:room.rows)*(project.tileSize??24);
    if((key==='x'||key==='y') && (!Number.isFinite(value)||value<0||value>=maximum))return;
    if(key==='name'){
      value=value.trim() || newInstanceName(actor.sprite,room.entities.filter((_,index)=>index!==selectedEntity));
      if(room.entities.some((entry,index)=>index!==selectedEntity && entry.name===value)){
        error='Use a different name for each instance in this room.';
        return;
      }
      error='';
    }
    editRoom(next=>{next.entities[selectedEntity][key]=value;});
  }
  let launchingPlaytest=$state(false);
  async function playNative(room,player){
    if(launchingPlaytest)return;
    launchingPlaytest=true;error='';
    try{
      if(!await finishScript() || dirty&&!await saveProject())return;
      await request('./api/playtest','POST',room?{room,player}:{});
    }catch(err){error=err.message;}
    finally{launchingPlaytest=false;}
  }
  let roomPlaytest=$state.raw(null), playtestFrame=$state(), playtestRoom=$state('');
  let playtestReady=$state(false), playerChoice=$state(''), playtestUrl=$state('');
  function playerInstances(id){
    const authored=roomAuthoring[id];
    if(authored)return Object.keys(authored.players??{});
    const entities=project?.rooms[id]?.entities??[];
    return instanceNames(entities).filter((_,index)=>entities[index].player!=null);
  }
  function playerOptions(id){
    return playerInstances(id).length ? [] : roomScripts.flatMap(({id:source,title})=>source===id?[]:
      playerInstances(source).map(entity=>({value:JSON.stringify([source,entity]),label:`${entity} — ${title}`,room:source,entity})));
  }
  const playtestPlayers=$derived(playerOptions(playtestRoom));
  function stopInlinePlaytest(){
    roomPlaytest=null;
    playtestUrl='';
  }
  function handlePlaytestMessage(event){
    if(event.origin===location.origin && event.source===playtestFrame?.contentWindow && event.data==='gamewaffle:stop-playtest')stopInlinePlaytest();
  }
  async function openRoomPlaytest(id,inline){
    if(busy||building||launchingPlaytest||!project.rooms[id])return;
    inline=inline&&!window.__GAMEWAFFLE_STUDIO__;
    if(!inline&&!dirty&&!scriptDirty&&!playerOptions(id).length)return launchPlaytest(id);
    playtestRoom=id;
    playerChoice='';playtestUrl='';playtestReady=false;
    const dialog={inline};
    roomPlaytest=dialog;
    // Render the dialog before flushing edits and resolving authored player assignments.
    await tick();
    const saved=await finishScript() && await saveProject();
    if(roomPlaytest!==dialog)return;
    if(!saved){stopInlinePlaytest();return;}
    playtestReady=true;
    if(inline&&!playtestPlayers.length)startRoomPreview();
  }
  function startInlinePlaytest(){
    return openRoomPlaytest(activeRoomCode?codeRoomId:roomId,true);
  }
  function changePlaytestRoom(id){
    playtestRoom=id;playerChoice='';playtestUrl='';
    if(!playtestPlayers.length)startRoomPreview();
  }
  function playerUrl(room,player){
    const url=new URL('./player.html',location.href);
    url.searchParams.set('playtest','1');
    if(room)url.searchParams.set('room',room);
    if(player){
      url.searchParams.set('playerRoom',player.room);
      url.searchParams.set('playerEntity',player.entity);
    }
    return url;
  }
  function startRoomPreview(){
    const player=playtestPlayers.find(option=>option.value===playerChoice);
    if(playtestPlayers.length&&!player&&playerChoice!=='none')return;
    if(roomPlaytest.inline){
      const url=playerUrl(playtestRoom,player);
      url.searchParams.set('inline','1');
      playtestUrl=url.href;
    }else{
      const id=playtestRoom;
      stopInlinePlaytest();
      launchPlaytest(id,player);
    }
  }
  function openTab(id){
    if(id!=='blocks')stopInlinePlaytest();
    else scriptPanelModule??=import('./ScriptPanel.svelte');
    mobilePane='Editor';

    if(id==='actors')assetKind='sprite';
    if(id==='assets'&&assetKind==='sprite')assetKind='source';
    error='';tab=id;
    if(id==='blocks'||id==='room')requestAnimationFrame(()=>document.querySelector(id==='blocks'?'.code-pane':'.map-pane')?.focus({preventScroll:true}));
  }
  function openShaderWorkspace(id,path){
    if(path&&!id)id=Object.keys(project.shaders??{}).find(key=>project.shaders[key].source===path);
    if(!path&&id)path=project.shaders?.[id]?.source;
    if(path!==shaderTarget?.path||!path)shaderTarget=path?{session:++shaderSession,id,path}:null;
    openTab('shaders');
  }
  function useShaderTemplate(template){
    shaderTarget={session:++shaderSession,template};
  }
  async function selectEntityScript(id){
    if((codeModule||gameCode||activeTileCode||activeRoomCode||codeSpriteId!==id) && !await finishScript(project.sprites[id]?.title??id))return false;
    codeModule='';gameCode=false;codeTile='';codeSpriteId=id;error='';
    spriteId=placementSprite=id;
    sidebarSelection={kind:'entity',id};
    return true;
  }
  async function selectRoomScript(id){
    const changed=codeModule||gameCode||activeTileCode||codeRoomId!==id;
    if(!project.rooms[id] || (changed&&!await finishScript(project.rooms[id]?.title??id)))return false;
    if(id!==roomId){
      roomPanel='layers';selectedEntity=-1;mapTool='select';hiddenLayers=new Set();
      roomId=id;layerIndex=chooseInitialLayer(project.rooms[id]);
      stopInlinePlaytest();
    }
    codeModule='';gameCode=false;codeTile='';codeSpriteId='';error='';
    sidebarSelection={kind:'room',id};
    return true;
  }
  async function openRoomScript(){
    if(await selectRoomScript(roomId))openTab('blocks');
  }
  function moveWorldRoom(id,position,previous){
    if(busy)return;
    for(const [room,origin] of Object.entries(previous))
      project.rooms[room].mapPosition=room===id?position:[...origin];
    mark('move of '+(project.rooms[id].title??id)+' on the world map');
  }
  async function writeWorldExit(id,edge,route){
    if(!await finishScript()||!await saveProject())throw Error(scriptBlocker||error||'Save your current edits first.');
    const path='./api/room-script/'+encodeURIComponent(id);
    const original=await request(path);
    const script=updateRoomExit(original,edge,route);
    const saved=await request(path,'PUT',script);
    recordFile(saved.edit,'exit edit in '+(project.rooms[id].title??id));
    saveScript(id,true,false,script,false,saved.roomAuthoring);
    scriptVersion++;
  }
  function selectView(id){
    openTab(id);
  }
  async function selectGameScript(){
    if(!await finishScript('Game script'))return false;
    codeModule='';gameCode=true;codeTile='';
    sidebarSelection={kind:'game'};
    return true;
  }
  async function openGameScript(){
    if(!await selectGameScript())return false;
    openTab('blocks');
    return true;
  }
  async function chooseGame(){
    if(!await selectGameScript())return;
    openTab(tab==='blocks'?'blocks':'game');
  }
  async function selectTileScript(id){
    const definition=project.tiles?.[id];
    if(!definition||!await finishScript(definition.title??id))return false;
    codeModule='';gameCode=false;codeTile=id;
    sidebarSelection={kind:'tileset',id:definition.source};
    return true;
  }
  async function openTileScript(id){
    if(!await selectTileScript(id))return false;
    openTab('blocks');
    return true;
  }
  async function selectScriptFile(kind,id){
    if(kind==='module')return openModule(id);
    if(kind==='game')return openGameScript();
    if(kind==='tile')return openTileScript(id);
    return kind==='room'?selectRoomScript(id):selectEntityScript(id);
  }
  async function chooseDefinition(id){
    if(tab==='room'){
      if(!await selectEntityScript(id))return;
      mobilePane='Editor';
      mapTool='spawn';
      return;
    }
    openDefinition(id,tab==='blocks'?'blocks':'actors');
  }
  function dragDefinition(event,id){
    event.dataTransfer.setData(spriteDragType,id);
    event.dataTransfer.effectAllowed='copy';
  }
  async function openDefinition(id,view='actors'){
    if(!await selectEntityScript(id))return;
    openTab(view);
  }
  function openEntityForm(){
    if(busy)return;
    newId='';newSource='';importFile=null;assetError='';addForm=true;
  }
  function openTiles(){
    assetKind='tile';
    openTab('assets');
  }
  async function selectTileset(path,id){
    if(tab==='blocks')return openTileScript(tileSets[path].includes(codeTile)?codeTile:id);
    if(tab==='room'){
      const selected=tileSets[path].includes(tileId)?tileId:id;
      if(!await selectTileScript(selected))return;
      tileId=selected;
      mapTool='paint';
      mobilePane='Editor';
      return;
    }
    sidebarSelection={kind:'tileset',id:path};
    openTiles();
    tileId=id;
    await tick();
    assetLibrary?.select(path);
  }
  function chooseInitialLayer(map){
    const layers=(map?.layers??[]).map((item,index)=>({item,index}));
    return layers.sort((a,b)=>Number(Boolean(b.item.collidable))-Number(Boolean(a.item.collidable))
      || (b.item.order??b.index)-(a.item.order??a.index)).at(0)?.index??0;
  }
  async function selectRoom(id,from='open'){
    if(!await selectRoomScript(id))return;
    if(from==='open')openTab('room');
    if(from==='sidebar'&&authoringView)mobilePane='Editor';
  }
  let leavingScript=$state('');
  async function finishScript(destination='selection'){
    if(!scriptDirty)return true;
    if(leavingScript)return false;
    leavingScript=destination;
    try{
      await afterPaint();
      if(await scriptPanel?.flush())return true;
    }finally{leavingScript='';}
    await tick();
    scriptBlocker=scriptPanel?.reportSaveError() || error || 'The script editor is busy. Try again when it is ready.';
    return false;
  }
  async function saveProject(){
    clearTimeout(projectTimer);
    if(building)return !dirty;
    if(projectWrite)await projectWrite;
    await snapshotTail;
    if(snapshotFailed)return false;
    if(!dirty)return true;
    if(projectWrite)return projectWrite;
    const saved=currentProject,index=currentIndex;
    projectWrite=(async()=>{
      try{
        const result=await request('./api/project','PUT',saved);
        roomAuthoring=result.roomAuthoring;
        setSaved(saved,index);
        await snapshotTail;
        refreshDirty();
        if(!dirty)status='Project saved';
        return !dirty;
      }catch(err){error=err.message;return false;}
    })().finally(()=>projectWrite=null);
    return projectWrite;
  }
  async function saveScript(id,isRoom,isGame,data,isTile,authoring,path,module){
    if(module){const next={...moduleTypes};delete next[module];if(data.collections?.types?.[module])next[module]=data.collections.types[module];moduleTypes=next;return;}
    if(authoring)roomAuthoring=authoring;
    if(isTile){status='Script saved';return;}
    if(isRoom){
      const background=initStatements(data).findLast(row=>row.op==='set_room_background_image')?.image;
      if(background==null)delete roomBackgrounds[id];else roomBackgrounds[id]=background;
      for(const key of roomSettingKeys)delete project.rooms[id][key];
      await patchSaved(roomSettingKeys.map(key=>({path:['rooms',id,key],remove:true})));
      await updateDirty(undefined,false);
    }
    if(isGame){
      gameScript={declarations:data.declarations,constants:data.constants,collections:data.collections};
      const keys=['flags','events','variables','controls','menus','camera','minimap'];
      for(const key of keys)delete project[key];
      project.gameScript=path;
      await patchSaved([...keys.map(key=>({path:[key],remove:true})),{path:['gameScript'],value:path}]);
      await updateDirty(undefined,false);
      status='Script saved';
      return;
    }
    const collection=isRoom?'rooms':'sprites';
    if(!project[collection][id].script){
      project[collection][id].script=path;
      await patchSaved([{path:[collection,id,'script'],value:path}]);
      await updateDirty(undefined,false);
    }
    status='Script saved';
  }
  async function rebuild(){
    busy=true;error='';
    try{
      await request('./api/rebuild','POST');
      const current=await request('./api/project');
      assets=current.assets; art=current.art; revision=current.revision;
      importNewTags();
      await updatePreviews(current.previewKey);
      status=dirty ? 'Unsaved project' : 'Assets rebuilt';
    }catch(err){error=err.message;}finally{busy=false;}
  }
  function dismissMenu(event){
    const menu=document.querySelector('.studio-menus details[open]');
    if(!menu)return;
    if(!menu.contains(event.target))menu.open=false;
    else if(event.target.closest('button,a')){
      menu.open=false;
      if(menu.contains(document.activeElement))menu.querySelector('summary').focus();
    }
  }
  function menuKeys(event){
    if(!['ArrowDown','ArrowUp','Home','End'].includes(event.key))return;
    const menu=event.target.closest?.('.studio-menus details');
    if(!menu || (!menu.open && !['ArrowDown','ArrowUp'].includes(event.key)))return;
    const actions=[...menu.querySelectorAll('button:not(:disabled),a[href]')];
    if(!actions.length)return;
    menu.open=true;
    const index=actions.indexOf(document.activeElement);
    const next=event.key==='Home'?0:event.key==='End'?actions.length-1:
      index<0?(event.key==='ArrowDown'?0:actions.length-1):
      (index+(event.key==='ArrowDown'?1:-1)+actions.length)%actions.length;
    event.preventDefault();
    actions[next].focus();
  }
  function saveShortcut(event){
    if (event.defaultPrevented || document.querySelector('dialog[open]')) return;
    menuKeys(event);
    if(event.defaultPrevented)return;
    if(event.key==='Escape'){
      const menu=document.querySelector('.studio-menus details[open]');
      if(menu){menu.open=false;menu.querySelector('summary').focus();event.preventDefault();return;}
    }
    if(!(event.ctrlKey||event.metaKey) || !project || debugging || recovery)return;
    const key=event.key.toLowerCase();
    if(key==='s'){
      event.preventDefault();
      const field=document.activeElement;
      if(field?.matches('main input, main textarea, main select') && !field.closest('.workspace')) {
        field.blur();
        field.focus({preventScroll:true});
      }
      saveEdits();
    }else if(!event.target.closest?.('input,textarea,select,[contenteditable=true],.workspace') && ['z','y'].includes(key)){
      event.preventDefault();
      if(!scriptDirty && !busy)restoreEdit(key==='z'&&!event.shiftKey);
    }
  }
  function playtest(event){
    event.preventDefault();
    return launchPlaytest();
  }
  function playMappedRoom(event){
    event.preventDefault();
    return openRoomPlaytest(roomId,false);
  }
  async function launchPlaytest(room,playerChoice){
    if(busy||building||launchingPlaytest)return;
    const url=playerUrl(room,playerChoice);
    if(window.__GAMEWAFFLE_STUDIO__)return playNative(room,playerChoice && {room:playerChoice.room,entity:playerChoice.entity});
    const pending=new URL(url);
    if(dirty||scriptDirty)pending.searchParams.set('waiting','1');
    const player=window.open(pending,'GameWafflePlaytest','popup,width=960,height=640');
    if(!player){error='Allow Studio to open a playtest window.';return;}
    if(pending.searchParams.has('waiting')){
      if(!await finishScript() || !await saveProject()){player.close();return;}
      if(!player.closed)player.location.replace(url);
    }
    player.focus();
  }
  async function saveThenOpen(event){
    if(busy){event.preventDefault();return;}
    if(!dirty && !scriptDirty)return;
    event.preventDefault();
    const link=event.currentTarget;
    const href=link.href;
    const download=link.getAttribute('download');
    if(!await finishScript() || !await saveProject())return;
    if(download==null){location.assign(href);return;}
    const action=document.createElement('a');
    action.href=href;
    action.download=download;
    action.click();
  }
  function addLayer(){
    const order=Math.min(10000,Math.max(-1,...sortedLayers.map(item=>item.order))+1);
    editRoom(next=>next.layers.push({name:`Layer ${next.layers.length+1}`,order,collidable:false,cells:[]}));
    layerIndex=room.layers.length-1;
  }
  async function duplicateRoom(){
    if(busy||!newRoomName.trim())return;
    busy=true;error='';
    try{
      if(!await finishScript()||!await saveProject())return;
      const {id,project:updated,edit,roomAuthoring:authoring}=await request('./api/room-copy/'+encodeURIComponent(roomId),'POST',{name:newRoomName});
      await setSavedValue(updated);
      await applyProject(savedProject,false);
      roomAuthoring=authoring;
      recordFile(edit,'duplicate room '+newRoomName.trim());
      roomOperation='';
      await selectRoom(id);
    }catch(err){error=err.message;}finally{busy=false;}
  }
  function addRoom(){
    const title=newRoomName.trim();
    if(!title)return;
    const id=resourceName(title,'room',[project.rooms]);
    project.rooms[id]={title,...starterRoom(newRoomView,project.tileSize??24,{rows:15})};
    roomOperation='';
    selectRoom(id);
    updateDirty('creation of '+title);
  }
  const tileSizeConflict=$derived(pendingTileSize!=null && (
    Object.values(project?.tiles??{}).some(tile=>art[tile.source]?.width!==pendingTileSize||art[tile.source]?.height!==pendingTileSize)
    || Object.values(project?.rooms??{}).some(room=>Math.max(room.cols,room.rows)*pendingTileSize>4096)
  ));
  function changeTileSize(){
    if(tileSizeConflict || !tileSizes.includes(pendingTileSize))return;
    const scale=pendingTileSize/(project.tileSize??24);
    for(const room of Object.values(project.rooms)){
      for(const entity of room.entities){entity.x*=scale;entity.y*=scale;}
    }
    project.tileSize=pendingTileSize;
    pendingTileSize=null;
    updateDirty('project tile size');
  }
  function groupTiles(tiles){
    const sets=Object.create(null);
    for(const [id,tile] of Object.entries(tiles))(sets[tile.source]??=[]).push(id);
    return sets;
  }
  function setName(path){return project.assetInfo?.[path]?.name??path.split('/').pop().replace(/\.[^.]+$/,'');}
  function tileLabel(id){return project.tiles?.[id]?.tag?.split(':')[0].trim()||project.tiles?.[id]?.title||id;}
  function selectSource(path,file=null){
    importFile=file;newSource=path;assetError='';
    if(!newId)newId=path.split('/').at(-1).replace(/\.[^.]+$/,'');
  }
  async function createEntity(){
    if(busy)return;
    const label=newId.trim();
    if(!newSource||!label)return;
    const id=resourceName(label,'entity',[project.sprites??{}]);
    busy=true;assetError='';
    try{
      if(importFile){
        const response=await fetch('./api/import?name='+encodeURIComponent(importFile.name)+'&kind=sprite',{method:'POST',body:importFile});
        const result=await response.json();
        if(!response.ok)throw Error(result.error);
        recordFile(result.edit);newSource=result.path;importFile=null;
        const current=await request('./api/project');assets=current.assets;art=current.art;
      }
      if(art[newSource]?.error)throw Error(art[newSource].error);
      (project.sprites??={})[id]={source:newSource,title:label,physics:{},gravityMode:'room'};
      spriteId=id;
      mark('creation of '+label);
      addForm=false;
    }catch(err){assetError=String(err.message??err);}
    finally{busy=false;}
  }
  function tagSlug(tag){return tileTagName(tag).toLowerCase().replace(/[^a-z0-9_-]+/g,'-');}
  function importNewTags(previousArt){
    let added=false;
    for(const [path,ids] of Object.entries(groupTiles(project.tiles??{}))){
      const tags=art[path]?.tags;
      if(!tags?.length)continue;
      const previous=previousArt?.[path]?.tags;
      if(previous && previous[0]!==tags[0]){
        for(const id of ids){
          const tile=project.tiles[id];
          if(tile.tag==null && (!previous.length || tags.includes(previous[0]))){
            tile.tag=previous[0]??'';
            added=true;
          }
        }
      }
      for(const id of ids){
        const tile=project.tiles[id];
        if(!tile.tag)continue;
        const resolved=resolveTileTag(tags,tile.tag);
        if(resolved!==undefined && resolved!==tile.tag){
          tile.tag=resolved;
          added=true;
        }
      }
      const first=project.tiles[ids[0]];
      const suffix=first.tag && '-'+tagSlug(first.tag);
      const stem=first.setPrefix ?? (suffix && ids[0].endsWith(suffix)
        ? ids[0].slice(0,-suffix.length) : ids[0]);
      const result=addTags(path,stem);
      if(result.added)added=true;
    }
    if(added)mark();
    return added;
  }
  function addTags(path,stem){
    const tags=art[path]?.tags??[];
    const collection=project.tiles??={};
    const existing=Object.entries(collection).filter(([,tile])=>tile.source===path);
    const assigned=new Set(existing.map(([,tile])=>resolveTileTag(tags,tile.tag)??tile.tag??''));
    let first=existing[0]?.[0];
    let added=false;
    for(const [index,tag] of (tags.length?tags:['']).entries()){
      if(assigned.has(tag))continue;
      const slug=tagSlug(tag);
      const base=tag?stem+'-'+(slug||String(index+1)):stem;
      let id=base,n=2;
      while(Object.hasOwn(collection,id))id=base+'-'+n++;
      const name=project.assetInfo?.[path]?.name;
      collection[id]={source:path,setPrefix:stem,tag,physics:{},...(name?{title:tileAssetTitle(name,tag)}:{})};
      assigned.add(tag);
      added=true;
      first??=id;
    }
    return {first,added};
  }
  async function uploadLibraryAsset(data){
    if(!await saveEdits())throw Error('Save the current project or script before loading assets');
    busy=true;
    try{
      const response=await fetch('./api/assets',{method:'POST',body:encodeCbor(data)});
      return (await applyLibraryAsset(response,'import of '+data.name,'Asset loaded')).path;
    }finally{busy=false;}
  }
  async function saveLibraryShader(data,session){
    if(!await saveEdits())throw Error('Save the current project or script before saving the shader');
    busy=true;
    try{
      const response=await fetch('./api/shaders',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify(data)});
      const result=await applyLibraryAsset(response,'shader edit in '+data.name,'Shader saved');
      shaderDrafts.delete(session.id??'template:'+session.template);
      if(shaderTarget?.session===session.session)shaderTarget={session:session.session,id:result.id,path:result.path};
      return result;
    }finally{busy=false;}
  }
  async function applyLibraryAsset(response,label,message){
    const result=await response.json();
    if(!response.ok)throw Error(result.error);
    project=result.project;
    assets=result.assets;art=result.art;revision=result.revision;
    shaderDefinitions=result.shaderDefinitions??{};
    await setSavedValue(project);
    await updateDirty(undefined,false);
    recordFile(result.edit,label);
    await updatePreviews(result.previewKey);
    status=message;
    return result;
  }
  function createAssetFolder(parent,name,record=true){
    name=name.trim();
    if(!name||name==='.'||name==='..'||/[\\/\x00-\x1f\x7f]/.test(name))throw Error('Enter a folder name without slashes');
    const path=parent?parent+'/'+name:name;
    const folders=project.assetFolders??[];
    if(folders.some(folder=>folder.toLowerCase()===path.toLowerCase()))throw Error('A folder with that name already exists');
    project.assetFolders=[...folders,path];
    if(record)mark('new folder');
    return path;
  }
  let sidebarFolderDialog=$state(null), sidebarMove=$state(null), moveDestination=$state('');
  function sidebarEntry(kind,id,name,source){
    const folder=project.sidebarPlacement?.[kind]?.[id]??project.assetInfo?.[source]?.folder??'';
    return {id,name,folder,text:id+' '+name};
  }
  const sidebarRooms=$derived(Object.entries(project?.rooms??{}).map(([id,room])=>sidebarEntry('room',id,room.title??id)));
  const sidebarEntities=$derived(Object.entries(project?.sprites??{}).map(([id,entity])=>sidebarEntry('entity',id,entity.title??id,entity.source)));
  const sidebarTilesets=$derived(Object.keys(tileSets).map(path=>sidebarEntry('tileset',path,setName(path),path)));
  function createSidebarFolder(name){
    const {kind,parent}=sidebarFolderDialog;
    const path=createAssetFolder(parent,name,false);
    const folders=project.sidebarFolders??{};
    project.sidebarFolders={...folders,[kind]:[...(folders[kind]??[]),path]};
    mark('new folder');
    sidebarFolderDialog=null;
  }
  function openSidebarMove(kind,entry){
    moveDestination=entry.folder;
    sidebarMove={kind,...entry};
  }
  function moveSidebarEntry(event){
    event.preventDefault();
    const {kind,id}=sidebarMove;
    moveSidebarItem(kind,id,moveDestination);
    sidebarMove=null;
  }
  function moveSidebarItem(kind,id,destination){
    if(kind==='tileset'){
      const info={kind:'tile',...project.assetInfo?.[id],folder:destination};
      project.assetInfo={...project.assetInfo,[id]:info};
    }else{
      const placements=project.sidebarPlacement??{};
      project.sidebarPlacement={...placements,[kind]:{...placements[kind],[id]:destination}};
    }
    mark('move to folder');
    return true;
  }
  function dropSidebarItem(kind,item,destination){
    if(!item.folder)return moveSidebarItem(kind,item.id,destination);
    const source=item.id, name=source.split('/').at(-1);
    const target=destination?destination+'/'+name:name;
    const contains=path=>path===source||path?.startsWith(source+'/');
    if(contains(destination)||source===target)return false;
    const folders=project.assetFolders??[];
    if(folders.some(path=>path.toLowerCase()===target.toLowerCase())){
      error='A folder named '+name+' already exists there.';
      return false;
    }
    const move=path=>contains(path)?target+path.slice(source.length):path;
    project.assetFolders=folders.map(move);
    if(project.sidebarFolders)project.sidebarFolders=Object.fromEntries(Object.entries(project.sidebarFolders)
      .map(([category,paths])=>[category,paths.map(move)]));
    if(project.sidebarPlacement)project.sidebarPlacement=Object.fromEntries(Object.entries(project.sidebarPlacement)
      .map(([category,items])=>[category,Object.fromEntries(Object.entries(items).map(([id,path])=>[id,move(path)]))]));
    if(project.assetInfo)project.assetInfo=Object.fromEntries(Object.entries(project.assetInfo)
      .map(([path,info])=>[path,contains(info.folder)?{...info,folder:move(info.folder)}:info]));
    mark('move folder');
    return true;
  }
  function editLibraryAsset(asset,{name,tags,folder=asset.folder,soundFont}){
    const renamed=name!==asset.name,retagged=JSON.stringify(tags)!==JSON.stringify(asset.tags);
    const remixed=soundFont!==undefined&&setMidiSoundFont(project,asset.path,soundFont);
    if(!renamed&&!retagged&&!remixed&&folder===asset.folder)return;
    const info={kind:asset.kind,...project.assetInfo?.[asset.path],name,tags};
    if(folder)info.folder=folder;else delete info.folder;
    project.assetInfo={...project.assetInfo,[asset.path]:info};
    if(renamed)for(const link of asset.linked){
      const collection={shader:'shaders',sprite:'sprites',tile:'tiles',font:'bitfonts',sound:'audio'}[link.kind];
      if(!collection)continue;
      const object=project[collection]?.[link.id];
      if(typeof object==='string')project[collection][link.id]={source:object,title:name};
      else if(object)object[link.kind==='font'?'name':'title']=link.kind==='tile'?tileAssetTitle(name,object.tag):name;
    }
    mark('asset details');
  }
  function libraryPreview(asset){
    const entry=asset.linked.find(link=>link.kind===asset.kind);
    if(asset.kind==='sprite'&&spriteArt[entry?.id])return spriteArt[entry.id];
    if(asset.kind==='tile'&&tileArt[entry?.id]?.[0])return tileArt[entry.id][0];
    if(asset.kind==='cover'&&project.coverImage===asset.path&&coverPreview)return coverPreview;
    const image=art[asset.path];
    return image&&!image.error?'./api/room-art?path='+encodeURIComponent(asset.path)+'&revision='+image.revision:'';
  }
  async function openLibraryAsset(link){
    if(link.kind==='sprite')openDefinition(link.id);
    else if(link.kind==='tile')openTileScript(link.id);
    else if(link.kind==='font')bitfontsPanel?.open(link.id);
  }
  async function editSourceFile(path){
    error='';
    try{await request('./api/open-asset','POST',{path});}
    catch(err){error=err.message;}
  }
  function set(target,key,value){
    if(value===''||value===undefined)delete target[key];else target[key]=value;
    mark();
  }
  function preventFileNavigation(event){
    const transfer=event.dataTransfer;
    if(transfer&&(Array.from(transfer.types).includes('Files')||transfer.files.length))event.preventDefault();
  }
</script>

{#snippet editSource(path)}
  {#if editableArtFile.test(path??'')}
    <button type="button" class="icon-button" aria-label="Open source in default editor" title="Open source in default editor"
      onclick={()=>editSourceFile(path)}><ExternalLink size={16}/></button>
  {/if}
{/snippet}

{#snippet sidebarNewFolder(kind,label)}
  <button type="button" class="small-button icon-button" title={'New folder in '+label} aria-label={'New folder in '+label}
    disabled={busy} onclick={()=>sidebarFolderDialog={kind,parent:''}}><FolderPlus size={14}/></button>
{/snippet}

{#if sidebarFolderDialog}
  <NewFolderDialog parent={sidebarFolderDialog.parent} onCreate={createSidebarFolder} onClose={()=>sidebarFolderDialog=null}/>
{/if}
{#if sidebarMove}
  <Modal title={'Move '+sidebarMove.name+' to folder'} onClose={()=>sidebarMove=null}>
    <form onsubmit={moveSidebarEntry}>
      <label>Destination
        <select bind:value={moveDestination}>
          <option value="">Category root</option>
          {#each (project.assetFolders??[]).toSorted() as path}<option value={path}>{path}</option>{/each}
        </select>
      </label>
      <div class="dialog-actions">
        <button type="button" onclick={()=>sidebarMove=null}>Cancel</button>
        <button class="primary" disabled={moveDestination===sidebarMove.folder}>Move</button>
      </div>
    </form>
  </Modal>
{/if}

<svelte:window onkeydown={saveShortcut} onclick={dismissMenu} onmessage={handlePlaytestMessage}
  ondragover={preventFileNavigation} ondrop={preventFileNavigation} />

<header class="appbar">
  <div class="brand">
    <img src={productIcon} width="32" height="32" alt="">
    <div><h1>GameWaffle Studio</h1><small>{project?.name ?? 'Sprite game editor'}</small></div>
  </div>
  <div class="row actions">

    <span class="status" role="status" title={scriptStatus||status}>{scriptStatus||status}</span>
    <a class="button primary" href={building?undefined:'./player.html?playtest=1'} aria-disabled={building||launchingPlaytest||undefined} onclick={playtest}><Play size={14}/>Play game</a>
  </div>
</header>
<nav class="studio-menus" aria-label="Application menu">
    <details bind:this={fileMenu} name="studio-menu" class="export-menu"><summary>File</summary><div class="card">
        <a href="./projects?action=manager" onclick={saveThenOpen}>Project Manager</a>
        <a href="./projects?action=new" onclick={saveThenOpen}>New project…</a>
        <a href="./projects?action=open" onclick={saveThenOpen}>Open project…</a>
        <button onclick={saveEdits} disabled={(!dirty&&!scriptDirty)||busy||debugging||!!recovery} aria-keyshortcuts="Control+S Meta+S">Save</button>
        <button onclick={openExport} disabled={!project||busy||debugging||!!recovery}>Export…</button>
      </div>
    </details>
    <details name="studio-menu" class="export-menu"><summary>Edit</summary><div class="card">
      <button disabled={busy||scriptDirty||!historyStatus.undo} onclick={()=>restoreEdit(true)} aria-keyshortcuts="Control+Z Meta+Z">{historyStatus.undo?'Undo '+historyStatus.undo:'Undo'}</button>
      <button disabled={busy||scriptDirty||!historyStatus.redo} onclick={()=>restoreEdit(false)} aria-keyshortcuts="Control+Shift+Z Meta+Shift+Z">{historyStatus.redo?'Redo '+historyStatus.redo:'Redo'}</button>
    </div></details>
    <details name="studio-menu" class="export-menu"><summary>Tools</summary><div class="card">
      <button onclick={debugRoom} disabled={busy||!project||(browserStudio&&!crossOriginIsolated)}>Debug room</button>
      <button onclick={rebuild} disabled={busy||!project}>Rebuild assets</button>
        {#if !browserStudio}<button onclick={()=>{updatesOpen=!updatesOpen;if(updatesOpen)checkReleases();}}>Updates</button>{/if}
    </div></details>
</nav>
<ExportDialog bind:this={exportDialog} basename={exportName} {localization} onSave={prepareExport} onClose={()=>fileMenu.querySelector('summary').focus()}/>
{#if roomPlaytest && project.rooms[playtestRoom]}
  <Modal title="Play room" wide={roomPlaytest.inline} onClose={stopInlinePlaytest}>
    {#if roomPlaytest.inline}
      <div class="playtest-toolbar row">
        <SearchSelect label="Playtest room" value={playtestRoom} options={roomScripts.map(({id,title})=>({value:id,label:title}))}
          onChange={changePlaytestRoom} disabled={!playtestReady}/>
        <button type="button" onclick={stopInlinePlaytest}>Close</button>
      </div>
    {/if}
    {#if playtestReady && !playtestUrl}
      <form onsubmit={event=>{event.preventDefault();startRoomPreview();}}>
        {#if playtestPlayers.length}
          <label>Player entity
            <select bind:value={playerChoice} required>
              <option value="" disabled>Choose…</option>
              <option value="none">No player</option>
              {#each playtestPlayers as option (option.value)}<option value={option.value}>{option.label}</option>{/each}
            </select>
          </label>
        {/if}
        <div class="dialog-actions">
          {#if !roomPlaytest.inline}<button type="button" onclick={stopInlinePlaytest}>Cancel</button>{/if}
          <button type="submit" class="primary" disabled={playtestPlayers.length>0&&!playerChoice}><Play size={14}/>Play room</button>
        </div>
      </form>
    {/if}
    {#if playtestUrl}
      <iframe bind:this={playtestFrame} class="inline-playtest" title="Game playtest" onload={()=>playtestFrame?.focus()} src={playtestUrl}></iframe>
    {/if}
  </Modal>
{/if}
{#if coverEdit}
  <Modal title="Crop cover art" busy={coverSaving} onClose={()=>coverEdit=null}>
    <form onsubmit={event=>{event.preventDefault();saveCover();}}>
      <CoverCrop file={coverEdit.file} path={coverEdit.path} bind:crop={coverCrop}
        bind:upload={coverUpload} bind:ready={coverReady} disabled={coverSaving}/>
      {#if coverError}<p class="error" role="alert">{coverError}</p>{/if}
      <div class="dialog-actions">
        <button type="button" disabled={coverSaving} onclick={()=>coverEdit=null}>Cancel</button>
        <button class="primary" disabled={!coverReady||coverSaving}>{coverSaving?'Saving…':'Save cover'}</button>
      </div>
    </form>
  </Modal>
{/if}
{#if resourceDialog}
  <ResourceDialog suggestedName={resourceDialog.suggestedName} entry={resourceDialog.entry} locale={localization.locale}
    onAdd={addTextResource} onEdit={editTextResource} onClose={()=>resourceDialog=null}/>
{/if}
{#if nameDialog}
  {@const kind=nameDialog.kind}
  {@const label=kind[0].toUpperCase()+kind.slice(1)}
  <Modal title={nameDialog.rename?'Rename field':'New '+label} busy={creatingName} onClose={()=>nameDialog=null}>
    <form onsubmit={event=>{event.preventDefault();submitName();}}>
      <label>{label} name<input bind:value={newName} disabled={creatingName}></label>
      {#if nameDialog.rename}<p>Updates the Get, Set, and Change blocks for this field in the current script.</p>{/if}
      {#if nameError}<p class="error" role="alert">{nameError}</p>{/if}
      <div class="dialog-actions"><button type="button" disabled={creatingName} onclick={()=>nameDialog=null}>Cancel</button>
        <button class="primary" disabled={creatingName}>{nameDialog.rename?'Rename field':'Create '+kind}</button></div>
    </form>
  </Modal>
{/if}
{#if updatesOpen}
  <section class="card update-panel" aria-label="Release updates">
    {#each releases as release}
      <div class="row"><strong>{release.label}</strong><span>{release.installed}</span>
        {#if release.available}<button disabled={busy||checkingUpdates} onclick={()=>installRelease(release)}>Install {release.tag}</button>{:else}<small>Current</small>{/if}
      </div>
    {/each}
    <div class="row"><button disabled={busy||checkingUpdates} onclick={checkReleases}>{checkingUpdates?'Checking…':'Check again'}</button><button onclick={()=>updatesOpen=false}>Close</button></div>
  </section>
{/if}
{#if scriptBlocker || error || sourceError}<p role="alert" class="error banner">{scriptBlocker || error || sourceError}</p>{/if}
{#if assetWarnings.length}
  <details class="banner">
    <summary>{assetWarnings.length} asset {assetWarnings.length===1?'problem':'problems'} in playtest</summary>
    <ul>{#each assetWarnings as warning}<li>{warning}</li>{/each}</ul>
  </details>
{/if}
{#if debugging}
  {#await import('./Debugger.svelte') then {default: Debugger}}
    <Debugger room={roomId} onClose={()=>debugging=false}/>
  {/await}
{:else if recovery}
  <section class="row card" role="alert"><strong>Unsaved project edits</strong>
    <button onclick={async()=>{if(busy)return;busy=true;try{await applyProject(recovery,true);recovery=null;if(importNewTags())await updatePreviews();}catch(err){error=err.message;}finally{busy=false;}}}>Recover edits</button>
    <button onclick={()=>{recovery=null;draft.write(null);}}>Discard draft</button>
  </section>
{:else if project}
  <div class="mobile-tabs"><Sections labels={hasInspector?['Editor','Project','Settings']:['Editor','Project']} bind:value={mobilePane}/></div>
  <main class:coding={tab==='blocks'} class:shader-mode={tab==='shaders'} class:wide={['actors','game','world','shaders','resources'].includes(tab)||(tab==='assets'&&['audio','source'].includes(assetKind))} data-pane={mobilePane}>
    <aside class="project card">
      <div class="heading row"><h2>Project</h2></div>
      <small class="project-path">{browserStudio?"Browser storage":projectPath}</small>
      <label class="project-filter"><Search size={14}/><input type="search" aria-label="Find rooms, sprites, and tiles" placeholder="Find…" bind:value={filter}></label>
      {#if 'game script'.includes(filter.trim().toLowerCase())}
        {@const GameIcon=viewIcons.game}
        <button class="item" class:selected={sidebarSelection?.kind==='game'} aria-pressed={sidebarSelection?.kind==='game'}
          title={tab==='blocks'?'Open the Game script':'Select Game settings and the Game script'} onclick={chooseGame}>
          <GameIcon size={14}/><span>Game</span>
        </button>
      {/if}
      <section class="category" aria-label="Rooms">
        <div class="category-heading">
          <h3>Rooms</h3>
          <button class="small-button icon-button" title="New room" aria-label="New room" disabled={busy}
            onclick={()=>{newRoomName='';newRoomView='platformer';roomOperation='create';}}><Plus size={14}/></button>
          {@render sidebarNewFolder('room','Rooms')}
        </div>
        <SidebarFolderTree entries={sidebarRooms} folders={project.sidebarFolders?.room??[]} query={filter}
          onMove={entry=>openSidebarMove('room',entry)} onNewFolder={parent=>sidebarFolderDialog={kind:'room',parent}}
          onDrop={(item,path)=>dropSidebarItem('room',item,path)}>
          {#snippet children(id)}
          {@const selected=sidebarSelection?sidebarSelection.kind==='room'&&sidebarSelection.id===id:roomId===id}
          <button class="item" class:selected aria-pressed={selected} onclick={()=>selectRoom(id,'sidebar')}>
            <RoomIcon size={14}/><span>{project.rooms[id].title??id}</span>
          </button>
        {/snippet}</SidebarFolderTree>
      </section>
      <section class="category" aria-label="Entities">
        <div class="category-heading"><h3>Entities</h3>{@render sidebarNewFolder('entity','Entities')}</div>
        <SidebarFolderTree entries={sidebarEntities} folders={project.sidebarFolders?.entity??[]} query={filter}
          onMove={entry=>openSidebarMove('entity',entry)} onNewFolder={parent=>sidebarFolderDialog={kind:'entity',parent}}
          onDrop={(item,path)=>dropSidebarItem('entity',item,path)}>
          {#snippet children(id)}
          {@const selected=sidebarSelection?.kind==='entity'&&sidebarSelection.id===id}
          <button class="item" class:selected
            aria-pressed={selected}
            draggable={tab==='room' && ['spawn','select'].includes(mapTool)} ondragstart={event=>dragDefinition(event,id)}
            title={tab==='room'?'Choose entity for placement':tab==='blocks'?'Open entity script':'Open entity type'}
            onclick={()=>chooseDefinition(id)}>
            {#if spriteArt[id]}<img src={spriteArt[id]} alt="" draggable="false">{:else}<SquareUserRound size={14}/>{/if}<span>{project.sprites[id].title??id}</span>
          </button>
        {/snippet}</SidebarFolderTree>
      </section>
      <section class="category compact" aria-label="Tilesets">
        <div class="category-heading"><h3>Tilesets</h3>{@render sidebarNewFolder('tileset','Tilesets')}</div>
        <SidebarFolderTree entries={sidebarTilesets} folders={project.sidebarFolders?.tileset??[]} query={filter}
          onMove={entry=>openSidebarMove('tileset',entry)} onNewFolder={parent=>sidebarFolderDialog={kind:'tileset',parent}}
          onDrop={(item,path)=>dropSidebarItem('tileset',item,path)}>
          {#snippet children(path)}
          {@const first=tileSets[path][0]}
          <button class="item" title={path} class:selected={sidebarSelection?.kind==='tileset'&&sidebarSelection.id===path}
            aria-pressed={sidebarSelection?.kind==='tileset'&&sidebarSelection.id===path} onclick={()=>selectTileset(path,first)}>
            {#if tileArt[first]?.[0]}<img src={tileArt[first][0]} alt="">{:else}<Layers3 size={14}/>{/if}<span>{setName(path)}</span>
          </button>
        {/snippet}</SidebarFolderTree>
      </section>
      <section class="category compact" aria-label="Modules">
        <div class="category-heading"><h3>Modules</h3>
          <button class="small-button icon-button" title="New module" aria-label="New module" disabled={busy} onclick={newModule}><Plus size={14}/></button>
        </div>
        {#each modules.filter(name=>name.toLowerCase().includes(filter.trim().toLowerCase())) as name (name)}
          <button class="item" class:selected={codeModule===name&&tab==='blocks'} aria-pressed={codeModule===name&&tab==='blocks'} onclick={()=>openModule(name)}>
            <FileCode size={14}/><span>{name}</span>
          </button>
        {:else}
          {#if !filter.trim()}<small class="project-path">Share routines between scripts.</small>{/if}
        {/each}
      </section>
    </aside>
    <div class="work" aria-busy={!!leavingScript}>
      <nav class="row" aria-label="Editor views">
        {#each tabs as [id,title]}{@const Icon=viewIcons[id]}<button class:active={tab===id} aria-current={tab===id?'page':undefined} onclick={()=>selectView(id)}><Icon size={15}/>{title}</button>{/each}
      </nav>
      {#if leavingScript}<p role="status" class="empty card">Opening {leavingScript}…</p>{/if}
      <div class="author-panes" hidden={!authoringView} inert={!!leavingScript} style:visibility={leavingScript?'hidden':'visible'}>
        <section tabindex="-1" class="map-pane" hidden={tab!=='room'} aria-label="Room editor">
        {#if room}
        {#key roomId}
          <RoomMap {room} {roomId} {projectPath} size={project.tileSize??24} tiles={project.tiles??{}} sprites={project.sprites??{}}
            {tileArt} {spriteArt} {spriteSizes} {previewModes} {authoredVariants} {previewImage} backgroundColor={roomAuthoring[roomId]?.background??room?.background??(project.displayMode==='pixel'&&(project.colorProfile??'black-white')==='black-white'?'#ffffff':'#101a23')} backgroundUrl={roomBackground?'./api/room-art?path='+encodeURIComponent(roomBackground)+'&revision='+(art[roomBackground]?.revision??''):undefined} {layerIndex} bind:selectedEntity bind:tileId bind:spriteId={placementSprite} bind:tool={mapTool} authoring={roomAuthoring[roomId]} {busy}
            active={tab==='room'} {hiddenLayers} onEdit={replaceRoom} onPlacePlayer={placeRoomPlayer}
            onLayer={chooseLayer} onSprites={inspect=>{roomPanel='instances';if(inspect)mobilePane='Settings';}} onAssets={openTiles}
            onColliders={tile&&art[tile.source]?.width?()=>editingColliders={kind:'tiles',id:tileId}:undefined}
            onPlay={playMappedRoom} />
        {/key}
        {/if}
        </section>
        {#if scriptPanelModule}
        <section tabindex="-1" class="code-pane" hidden={tab!=='blocks'} aria-label={codeModule?'Module code':gameCode?'Game code':activeTileCode?'Tile code':activeRoomCode?'Room code':'Entity code'}>
          <div class="code-actions row">
            <button type="button" disabled={busy||launchingPlaytest||!room} onclick={startInlinePlaytest}><Play size={15}/>Play room…</button>
          </div>
        {#if codeModule||gameCode||activeTileCode||activeRoomCode||codeSpriteId}
          {#await scriptPanelModule}
            <p class="empty card" role="status">Loading code editor…</p>
          {:then {default: ScriptPanel}}
          {#key (codeModule?'module:'+codeModule:gameCode?'game':activeTileCode?'tile:'+codeTile:activeRoomCode?'room:'+codeRoomId:'entity:'+codeSpriteId)+':'+scriptVersion}<ScriptPanel bind:this={scriptPanel} isRoom={!codeModule&&activeRoomCode} isGame={!codeModule&&gameCode} isTile={!codeModule&&activeTileCode}
            title={gameCode?'Game script':activeTileCode?(tileScripts.find(tile=>tile.id===codeTile)?.title??codeTile):activeRoomCode?(codeRoom.title??codeRoomId)+' · Room script':codeSprite?.title??codeSpriteId}
            {roomScripts} {entityScripts} {tileScripts} {modules} moduleName={codeModule} onNewModule={newModule} tilePreview={!codeModule&&activeTileCode?tileArt[codeTile]?.[0]:undefined} onSelectFile={selectScriptFile} bind:mode={scriptMode}
            actorDefinition={gameCode||activeTileCode||activeRoomCode?null:codeSprite} newActor={!gameCode&&!activeTileCode&&!Object.hasOwn(savedManifest[activeRoomCode?'rooms':'sprites']??{},activeRoomCode?codeRoomId:codeSpriteId)} onBeforeSave={async()=>!dirty||await saveProject()} onFileEdit={recordFile} onNewEvent={newEvent} onNewField={newScriptField} onRenameField={(name,rename)=>askName('field',name,rename,undefined,true)}
            hasLegacyMovement={Object.values(project.rooms).some(room=>room.entities.some(entity=>entity.sprite===codeSpriteId&&entity.standardMovement))}
            initialMovement={roomView} onMovementPreset={({replaceLegacy})=>{
              if(!replaceLegacy)return;
              for(const map of Object.values(project.rooms)){
                for(const entity of map.entities)if(entity.sprite===codeSpriteId)delete entity.standardMovement;
              }
              updateDirty('movement settings for '+(codeSprite.title??codeSpriteId));
            }} sprite={gameCode?'game':activeTileCode?codeTile:activeRoomCode?codeRoomId:codeSpriteId} sprites={Object.keys(project.sprites??{})} animations={[...new Set(['default',...(art[codeSprite?.source]?.tags??[])])]} items={Object.keys(project.items??{})} {textKeys} localization={project.localization} menus={Object.keys(gameMenus)} references={activeRoomCode?{...blockReferences,names:instanceNames(codeRoom.entities??[]),layerNames:(codeRoom.layers??[]).map(layer=>layer.name).filter(Boolean)}:blockReferences} actions={[...buttons,...Object.keys(gameControls)]} bind:dirty={scriptDirty} bind:status={scriptStatus} onSave={saveScript} />{/key}
          {:catch}
            <p class="empty card" role="alert">Could not load the code editor. Reopen the project to try again.</p>
          {/await}
        {:else}<p class="empty card">Create an entity to edit its script.</p>{/if}
        </section>
        {/if}
      </div>
      {#if !authoringView&&!leavingScript}<section class="aux-pane" aria-label="Project tools">
      {#if tab==='world' && room}
        {#await import('./World.svelte') then {default: World}}
          <World rooms={project.rooms} authoring={roomAuthoring} start={project.start} {roomId}
            {tileArt} {authoredVariants} {previewImage} flags={Object.keys(gameFlags)}
            onSelect={id=>selectRoom(id,'world')} onScript={openRoomScript} onMove={moveWorldRoom} onExit={writeWorldExit}/>
        {/await}
      {:else if tab==='game'}
        <section class="card asseteditor" aria-label="Game settings">
          <div class="row heading"><h2>Game</h2><button type="button" onclick={openGameScript}><Blocks size={15}/>Open game script</button></div>
          <div class="project-options">
            {#if assemblyScript}
              <section aria-label="Script runtime">
                <h3>Scripting</h3>
                <label>Runtime <select value={project.scriptRuntime??'v2'} onchange={event=>set(project,'scriptRuntime',event.currentTarget.value)}>
                  <option value="v2">V2 (compatible)</option>
                  <option value="v3">V3 (AssemblyScript / WebAssembly)</option>
                </select></label>
              </section>
            {/if}
            <section aria-label="Display settings">
              <h3>Display</h3>
              <div class="field-row">
                <label>Mode <select value={project.displayMode??'standard'} onchange={event=>set(project,'displayMode',event.currentTarget.value)}>
                  {#each Object.entries(displayModes) as [id,label]}<option value={id}>{label}</option>{/each}
                </select></label>
                <label>Color profile <select value={project.colorProfile??''} onchange={event=>set(project,'colorProfile',event.currentTarget.value)}>
                  <option value="">Default ({project.displayMode==='pixel'?'Black and white':'Original'})</option>
                  {#each Object.entries(colorProfiles) as [id,label]}<option value={id}>{label}</option>{/each}
                </select></label>
              </div>
            </section>
            <section aria-label="Text settings">
              <h3>Text &amp; HUD</h3>
              <div class="field-row">
                <label><input type="checkbox" checked={project.fontColor!=null}
                  onchange={event=>set(project,'fontColor',event.currentTarget.checked?'#ffffff':'')}>Use a custom font color</label>
                <label>Default font color <input type="color" aria-label="Default font color" value={project.fontColor??'#ffffff'}
                  disabled={project.fontColor==null} onchange={event=>set(project,'fontColor',event.currentTarget.value)}></label>
              </div>
            </section>
            <section aria-label="Cartridge sharing">
              <h3>Online play</h3>
              <label><input type="checkbox" checked={project.shareable!==false}
                onchange={event=>set(project,'shareable',event.currentTarget.checked)}> Let players download this cartridge when they join</label>
            </section>
            <EncounterTables tables={project.encounters??{}} sprites={project.sprites??{}} onChange={(tables,removed)=>{
              if(removed)for(const map of Object.values(project.rooms))for(const entity of map.entities??[]){
                if(entity.encounter===removed)delete entity.encounter;
              }
              set(project,'encounters',tables);
            }}/>
            <section aria-label="Tile grid">
              <h3>Tile grid</h3>
              <div class="row"><span>Tile size</span><strong>{project.tileSize??24} × {project.tileSize??24} px</strong>
                <button type="button" onclick={()=>pendingTileSize=project.tileSize??24}>Change tile size…</button>
              </div>
            </section>
            <section aria-label="Cartridge cover">
              <h3>Cartridge cover</h3>
              <div class="row">
                {#if project.coverImage&&coverPreview}<img class="cover-preview" src={coverPreview} alt="Cartridge cover art">{/if}
                <button type="button" disabled={busy} onclick={()=>coverPicker.click()}>Choose cover image…</button>
                {#if project.coverImage}
                  <button type="button" disabled={busy} onclick={()=>openCover({path:project.coverImage})}>Edit crop…</button>
                  <button type="button" disabled={busy} onclick={removeCover}>Remove cover</button>
                {/if}
                <input hidden type="file" aria-label="Cartridge cover image file" accept=".png,.jpg,.jpeg,.webp,.ase,.aseprite"
                  bind:this={coverPicker} onchange={event=>chooseCover(event.currentTarget)}>
              </div>
            </section>
          </div>
        </section>
      {:else if tab==='resources'}
        <Localization value={project.localization} resources={gameScript?.declarations?.resources}
          onChange={value=>set(project,'localization',value)} onAdd={select=>openResourceDialog('',select)} onGameScript={openGameScript}/>
      {:else if tab==='shaders'}
        {#await import('./ShaderWorkspace.svelte') then {default: ShaderWorkspace}}
          <ShaderWorkspace {project} files={assets} {shaderDefinitions} room={roomId} target={shaderTarget} drafts={shaderDrafts}
            onUpload={uploadLibraryAsset} onEdit={editLibraryAsset} onOpen={openLibraryAsset} onShader={openShaderWorkspace}
            onTemplate={useShaderTemplate} onSaveShader={saveLibraryShader} onClose={()=>shaderTarget=null}/>
        {/await}
      {:else if tab==='assets'}
        <AssetLibrary bind:this={assetLibrary} {project} files={assets} {shaderDefinitions} initialKind={assetKind==='tile'?'tile':''}
          previewFor={libraryPreview} onUpload={uploadLibraryAsset} onEdit={editLibraryAsset} onOpen={openLibraryAsset} onEditSource={browserStudio?undefined:editSourceFile} onShader={openShaderWorkspace} onCreateFolder={createAssetFolder}>
          {#snippet fontTools(visible)}
            <Bitfonts bind:this={bitfontsPanel} controlsVisible={visible} fonts={project.bitfonts??{}}
              sources={assets}
              onSave={(id,config)=>{
                (project.bitfonts??={})[id]=config;
                updateDirty('bitfont settings');
              }}/>
          {/snippet}
        </AssetLibrary>
      {:else if tab==='actors'}
        <section class="card asseteditor">
          <div class="row heading"><h2>Entities</h2><button onclick={openEntityForm}><Plus size={16}/>New entity…</button></div>
          <div class="field-row"><label>Entity type<select aria-label="Entity type" bind:value={spriteId}>
            {#each Object.keys(project.sprites??{}) as id}<option value={id}>{project.sprites[id].title??id}</option>{/each}
          </select></label>
          {#if spriteId}<button class="primary" onclick={()=>openDefinition(spriteId,'blocks')}><Blocks size={15}/>Open script</button>{/if}</div>
          {#if sprite}
              <div class="asset-source entity-art-source">
                <label class="stack">Source file <select value={sprite.source} onchange={e=>{
                  if(sprite.source!==e.currentTarget.value){
                    delete sprite.animation;
                    set(sprite,'source',e.currentTarget.value);
                  }
                }}>
                  {#each artFiles as file}<option value={file}>{file}</option>{/each}
                </select></label>
                {@render editSource(sprite.source)}
              </div>
              <div class="row">
                <button disabled={!art[sprite.source]?.width} onclick={()=>editingColliders={kind:'sprites',id:spriteId}}>Edit frame colliders…</button>
              </div>
              {#key spriteId}
                <EntityTags tags={entityTagLabels} selected={sprite.components??[]} resolveTag={resolveEntityTag} onChange={value=>set(sprite,'components',value)}/>
              {/key}
          {/if}
        </section>
      {/if}
      </section>{/if}
    </div>
    {#if hasInspector}<aside class="inspector card">
      {#if tab==='room' && room}
        <div class="panel-tabs row">
          {#each [['layers','Layers'],['room','Room'],['instances','Placed entities']] as [id,label]}
            <button class:selected={roomPanel===id} aria-pressed={roomPanel===id} onclick={()=>roomPanel=id}>{label}</button>
          {/each}
        </div>
        <button class="small-button room-script-link" onclick={openRoomScript}>Open room script</button>
        {#if roomPanel==='room'}
          <div class="row start-room">
            {#if (project.start??Object.keys(project.rooms)[0])===roomId}<small>Starting room</small>
            {:else}<button class="small-button" onclick={()=>set(project,'start',roomId)}>Set as starting room</button>{/if}
          </div>
          <label class="stack">Room name <input value={room.title??roomId} onchange={e=>setRoom('title',e.currentTarget.value)}></label>
          <div class="row"><small>{roomView==='top_down'?'Top-down':'Platformer'}</small>
            <button class="small-button" disabled={busy} onclick={()=>{newRoomName=(room.title??roomId)+' copy';roomOperation='duplicate';}}>Duplicate room…</button>
          </div>
          <div class="stack asset-source">
            <SearchSelect label="Background image" value={roomBackground??''} disabled={busy||importingBackground}
              options={[{value:'',label:'None'},...backgroundFiles.map(value=>({value,label:value.split('/').at(-1)}))]}
              onChange={async value=>{try{await setRoomBackground(roomId,value);}catch(err){error=err.message;}}}/>
            <button aria-label="Browse for background image" disabled={busy||importingBackground}
              onclick={()=>backgroundPicker.click()}>Browse…</button>
            <input hidden type="file" aria-label="Background image file" bind:this={backgroundPicker} accept=".png,.jpg,.jpeg,.ase,.aseprite"
              onchange={e=>importBackground(e.currentTarget)}>
          </div>
          {#key roomId}<RoomGeneration {room} {roomId} rooms={project.rooms} {roomAuthoring} view={roomView} size={project.tileSize??24} onScript={openRoomScript}
            onChange={value=>setRoom('generation',value)}/>{/key}
        {:else if roomPanel==='layers'}
          <div class="heading row mini"><h3>Draw order</h3><button class="small-button" disabled={busy} onclick={addLayer}>Add layer</button></div>
          {#each sortedLayers as {layer:item,index}}
            {@const hidden=hiddenLayers.has(index)}
            {@const visibilityAction=(hidden?'Show ':'Hide ')+item.name}
            <div class="layer-row">
              <button class="item" class:selected={layerIndex===index} aria-pressed={layerIndex===index} onclick={()=>chooseLayer(index)}>
                <Layers3 size={14}/><span>{item.name}</span><small>{(roomAuthoring[roomId]?.collision[index]??item.collidable)?'Collision on':'Visual only'}</small>
              </button>
              <button class="small-button icon-button" aria-label={visibilityAction} title={visibilityAction} onclick={()=>toggleLayer(index)}>
                {#if hidden}<EyeOff size={14}/>{:else}<Eye size={14}/>{/if}
              </button>
            </div>
          {/each}
          {#if layer}
            <label class="stack">Layer name <input value={layer.name} onchange={e=>changeLayer('name',e.currentTarget.value)}></label>
            <label class="stack">Layer order <input type="number" min="-10000" max="10000" value={layer.order??layerIndex} onchange={e=>{
              const value=e.currentTarget.valueAsNumber;
              if(Number.isInteger(value)&&Math.abs(value)<=10000)changeLayer('order',value);
            }}></label>
            <div class="row layer-actions">
              <button disabled={busy||sortedLayers[0]?.index===layerIndex} onclick={()=>moveLayer(-1)}>Move up</button>
              <button disabled={busy||sortedLayers.at(-1)?.index===layerIndex} onclick={()=>moveLayer(1)}>Move down</button>
            </div>
            {#if room.layers.length>1}<button class="small-button remove" onclick={()=>{if(layer.cells.length)roomOperation='removeLayer';else removeLayer();}}>Remove layer</button>{/if}
          {/if}
        {:else}
          {#if !room.entities.length}<p class="muted">Use Place entity on the room toolbar to add one.</p>{/if}
          <div class="instance-list">
            {#if room.entities.length>8}<input type="search" aria-label="Find placed entities" placeholder="Find placed entities" bind:value={instanceFilter}>{/if}
            <PagedList items={Object.entries(room.entities)} text={entry=>(entry[1].name??'')+' '+entry[1].sprite} query={room.entities.length>8?instanceFilter:''} label="placed entities">{#snippet children([key,entity])}
              {@const index=Number(key)}
              {@const player=roomAuthoring[roomId]?.players[entity.name??entity.sprite] ?? (roomAuthoring[roomId]?null:entity.player)}
              <button class="item" class:selected={selectedEntity===index} onclick={()=>{selectedEntity=index;mapTool='select';}}>
                <span>{entity.name ?? entity.sprite}</span>{#if player!=null}<small>Player {player+1}</small>{/if}
              </button>
            {/snippet}</PagedList>
          </div>
          {#if actor}
            {@const definition=project.sprites[actor.sprite]}
            {@const placementName=instanceNames(room.entities)[selectedEntity]}
            {@const players=roomAuthoring[roomId]?.players}
            {@const playerSlot=(players?players[placementName]:actor.player)??-1}
            <div class="row instance-source">
              <small>Entity type: {actor.sprite}</small>
              <button class="small-button" onclick={()=>openDefinition(actor.sprite)}>Edit type</button>
            </div>
            <label class="stack">Name in this room <input maxlength="64" value={actor.name} onchange={e=>changeActor('name',e.currentTarget.value)}></label>
            <label class="stack">Player slot
              <select aria-label="Player slot" value={playerSlot+1} disabled={busy} onchange={event=>{
                const slot=Number(event.currentTarget.value);
                event.currentTarget.value=String(playerSlot+1);
                placeRoomPlayer(roomId,undefined,slot,selectedEntity);
              }}>
                <option value="0">None</option>
                {#each [1,2,3,4] as slot}
                  <option value={slot} disabled={slot!==playerSlot+1&&Object.values(players??{}).includes(slot-1)}>Player {slot}</option>
                {/each}
              </select>
            </label>
            {#if playerSlot===-1}
              {#if Object.keys(project.encounters??{}).length||actor.encounter}
                <label class="stack">Encounter table <select value={typeof actor.encounter==='string'?actor.encounter:actor.encounter?'custom':''}
                  onchange={event=>changeActor('encounter',event.currentTarget.value||undefined)}>
                  <option value="">Fixed entity</option>
                  {#if Array.isArray(actor.encounter)}<option value="custom" disabled>Custom outcomes (source file)</option>{/if}
                  {#each Object.entries(project.encounters??{}) as [id,table]}<option value={id}>{table.name}</option>{/each}
                </select></label>
              {:else if room.generation}<p class="muted">Create an encounter table in Game to randomize this placement.</p>{/if}
            {/if}
            <div class="pair">
              <label class="stack">X position <input type="number" min="0" value={actor.x} onchange={e=>changeActor('x',e.currentTarget.valueAsNumber)}></label>
              <label class="stack">Y position <input type="number" min="0" value={actor.y} onchange={e=>changeActor('y',e.currentTarget.valueAsNumber)}></label>
            </div>
            {#key actor.name}
              <EntityTags tags={entityTagLabels} selected={actor.components??[]} inherited={definition?.components??[]}
                resolveTag={resolveEntityTag} onChange={value=>changeActor('components',value)}/>
            {/key}
            <button class="small-button remove" onclick={()=>{editRoom(next=>next.entities.splice(selectedEntity,1));selectedEntity=-1;}}>Remove from room</button>
          {/if}
        {/if}
      {:else}
        <div class="heading row"><h2>Tile tag</h2></div>
        {#if tile}
          <div class="tile-script-actions">
            <SearchSelect label="Tile tag" value={tileId}
              options={tileSets[tile.source].map(id=>({value:id,label:tileLabel(id)}))}
              onChange={value=>tileId=value}/>
            <button class="primary" onclick={()=>openTileScript(tileId)}>Edit tile script</button>
            <button class="tile-collider-action" disabled={busy||!art[tile.source]?.width} onclick={()=>editingColliders={kind:'tiles',id:tileId}}>Edit tile colliders…</button>
          </div>
        {/if}
      {/if}
    </aside>{/if}
  </main>
  {#if colliderTarget && art[colliderTarget.source]?.width}
    <ColliderEditor entity={colliderTarget} art={art[colliderTarget.source]} tile={editingColliders.kind==='tiles'}
      onClose={()=>editingColliders=null}
      onApply={(value,mode)=>{
        if(editingColliders.kind==='sprites'){
          if(mode)colliderTarget.collider=mode;else delete colliderTarget.collider;
        }
        set(colliderTarget,'frameColliders',value);
        editingColliders=null;
      }}/>
  {/if}
  {#if addForm}
    <Modal title="New entity" {busy} onClose={()=>addForm=false}>
      <form onsubmit={event=>{event.preventDefault();createEntity();}}>
        <label>Name<input bind:value={newId} required maxlength="100" disabled={busy}></label>
        <div class="row asset-source">
          <SearchSelect label="Source file" value={newSource}
            options={[...new Set([...(importFile?[importFile.name]:[]),...artFiles])].map(value=>({value,label:project.assetInfo?.[value]?.name??value.split('/').at(-1)}))}
            onChange={value=>{if(value!==importFile?.name)selectSource(value);}} disabled={busy}/>
          <button type="button" disabled={busy} onclick={()=>filePicker.click()}>Browse device…</button>
          <input hidden type="file" bind:this={filePicker} accept=".ase,.aseprite,.png"
            onchange={event=>{const file=event.currentTarget.files[0];if(file)selectSource(file.name,file);event.currentTarget.value='';}}>
        </div>
        {#if assetError}<p class="error" role="alert">{assetError}</p>{/if}
        <div class="dialog-actions">
          <button type="button" disabled={busy} onclick={()=>addForm=false}>Cancel</button>
          <button class="primary" disabled={busy||!newSource}>{busy?'Creating…':'Create'}</button>
        </div>
      </form>
    </Modal>
  {/if}
  {#if roomOperation==='create'}
    <Modal title="New Room" onClose={()=>roomOperation=''}>
      <form onsubmit={event=>{event.preventDefault();addRoom();}}>
        <label>Room name<input bind:value={newRoomName} maxlength="100" required></label>
        <label>Room template<select bind:value={newRoomView}>{#each roomStyles as [id,label]}<option value={id}>{label}</option>{/each}</select></label>
        <div class="dialog-actions"><button type="button" onclick={()=>roomOperation=''}>Cancel</button><button class="primary">Create room</button></div>
      </form>
    </Modal>
  {:else if roomOperation==='duplicate'}
    <Modal title="Duplicate Room" onClose={()=>roomOperation=''} {busy}>
      <form onsubmit={event=>{event.preventDefault();duplicateRoom();}}>
        <label>Room name<input bind:value={newRoomName} maxlength="100" required disabled={busy}></label>
        <p class="muted">Copy the layout, entities, and script into a separate room you can use as a template.</p>
        {#if error}<p role="alert">{error}</p>{/if}
        <div class="dialog-actions"><button type="button" disabled={busy} onclick={()=>roomOperation=''}>Cancel</button><button class="primary" disabled={busy}>Duplicate</button></div>
      </form>
    </Modal>
  {:else if roomOperation==='removeLayer'}
    <Modal title="Remove Layer" onClose={()=>roomOperation=''}>
      <p>Remove “{layer.name}” and its {layer.cells.length} painted {layer.cells.length===1?'tile':'tiles'}?</p>
      <div class="dialog-actions"><button onclick={()=>roomOperation=''}>Cancel</button><button class="primary" onclick={removeLayer}>Remove layer</button></div>
    </Modal>
  {/if}
  {#if pendingTileSize!=null}
    <Modal title="Project Tile Size" onClose={()=>pendingTileSize=null}>
      <form onsubmit={event=>{event.preventDefault();changeTileSize();}}>
        <label>Tile size<select bind:value={pendingTileSize}>
          {#each tileSizes as size}<option value={size}>{size} × {size} px</option>{/each}
        </select></label>
        {#if tileSizeConflict}
          <p role="status">The new size must match your registered tile art and keep every room within 4096 pixels per side.</p>
        {:else}
          <p>Changing the grid resizes all rooms and scales instance positions to match.</p>
        {/if}
        <div class="dialog-actions"><button type="button" onclick={()=>pendingTileSize=null}>Cancel</button>
          <button class="primary" disabled={tileSizeConflict||pendingTileSize===(project.tileSize??24)}>Apply</button></div>
      </form>
    </Modal>
  {/if}
{/if}
<style>
  .tile-script-actions{display:grid;grid-template-columns:minmax(0,1fr) auto;gap:.4rem;align-items:end;}
  .tile-collider-action{grid-column:1/-1;justify-self:start;}
  .layer-row{display:grid;grid-template-columns:minmax(0,1fr) auto;align-items:center;gap:.25rem}
  .room-script-link{margin-bottom:.45rem}
  .update-panel{display:grid;gap:.45rem;padding:.55rem .75rem}.update-panel strong{min-width:8rem}
  .project-path{display:block;overflow-wrap:anywhere;font-size:.69rem;margin-bottom:.4rem}.project-filter{display:flex;align-items:center;gap:.3rem}.project-filter input{min-width:0}.actions{flex:1;}
  .actions{min-width:0;flex-wrap:nowrap}.actions .status{flex:1;text-align:end;margin-left:auto;}
  .appbar{display:flex;justify-content:space-between;align-items:center;gap:1rem;border-bottom:1px solid var(--line);padding:.4rem .65rem;}
  .status{font-size:.76rem;color:var(--muted);margin-right:.15rem;white-space:nowrap;overflow:hidden;text-overflow:ellipsis;}
  .banner{margin:.6rem 1.1rem 0;padding:.55rem .65rem;border:1px solid #79505d;border-radius:7px;background:#30242f;}
  main{display:grid;grid-template-columns:minmax(155px,185px) minmax(300px,1fr) minmax(210px,255px);gap:1px;align-items:stretch;padding:0;background:var(--line);}
  .project,.inspector{padding:.65rem;}
  .work{min-width:0;background:var(--bg);padding:.45rem;}
  .heading{justify-content:space-between;margin-bottom:.55rem;}
  h2{font-size:.94rem;}
  h3{font-size:.72rem;font-weight:700;color:var(--muted);}
  .category{border-top:1px solid var(--line);padding-top:.58rem;margin-top:.65rem;}
  .category-heading{display:flex;align-items:center;gap:.2rem;margin-bottom:.2rem;}
  .category-heading h3{flex:1;margin:0;}
  .category-heading button{padding:.17rem;border-color:transparent;background:none;}
  .item{display:flex;align-items:center;gap:.45rem;width:100%;border-color:transparent;background:none;text-align:left;font-size:.79rem;padding:.35rem .35rem;}
  .item.selected{background:#352e3e;border-color:#62536b;}
  .item small{margin-left:auto;font-size:.66rem;}
  .item img{width:12px;height:12px;object-fit:contain;image-rendering:pixelated;flex-shrink:0;}
  nav{margin-bottom:.4rem;border-bottom:1px solid var(--line);gap:1px;}
  nav button{background:none;border-color:transparent;font-size:.8rem;}
  nav .active{color:var(--accent);border-bottom:2px solid var(--accent);background:var(--panel);}
  .panel-tabs{border-bottom:1px solid var(--line);padding-bottom:.45rem;margin-bottom:.45rem;}
  .layer-actions,.remove{margin-top:.55rem;}
  .inspector{max-height:calc(100dvh - 5.6rem);overflow:auto;}
  .stack{display:grid;gap:.23rem;color:var(--muted);font-size:.75rem;margin-top:.45rem;}
  .pair{display:grid;grid-template-columns:1fr 1fr;gap:0 .46rem;}
  .mini{margin-top:.75rem;margin-bottom:.26rem;}
  .asseteditor,.empty{padding:.8rem;}
  .asseteditor .stack{max-width:34rem;}
  .start-room{margin-bottom:.15rem;}
  .asset-source{align-items:end;display:grid;grid-template-columns:minmax(0,1fr) auto;gap:.45rem;}
  .project-options{display:grid;gap:.75rem}
  .project-options section{display:grid;gap:.38rem;border-top:1px solid var(--line);padding-top:.5rem}
  .project-options h3{color:var(--text);font-size:.83rem;margin:0}
  .code-actions{justify-content:flex-end;padding-bottom:.3rem}
  .cover-preview{width:4rem;height:4rem;object-fit:contain;background:var(--well);border:1px solid var(--line)}
  .instance-list{display:grid;gap:1px;}
  .instance-source{margin-top:.55rem;}
  .instance-source small{flex-basis:100%;font-size:.72rem;}
  .entity-art-source,.asseteditor :global(.tags){max-width:34rem;}
  .mobile-tabs{display:none;}
  main.wide{grid-template-columns:minmax(155px,185px) minmax(0,1fr);}
  main.shader-mode{grid-template-columns:minmax(0,1fr)}
  main.shader-mode[data-pane="Editor"]>.project{display:none}
  .pair{grid-template-columns:repeat(2,minmax(0,1fr));}
  option,label{overflow-wrap:anywhere}
  .project,.inspector{min-width:0;}.item span{overflow-wrap:anywhere;}
  @media(min-width:1101px){
    :global(.studio #app){height:100dvh;display:flex;flex-direction:column;}
    main{min-height:0;flex:1;}
    .work,.project,.inspector{overflow:auto;min-height:0;max-height:none;scrollbar-gutter:stable;}
  }
  @media(max-width:1100px){
    main,main.wide{display:block;padding:.4rem;min-height:0;overflow:auto;flex:1;}
    :global(.studio #app){height:100dvh;display:flex;flex-direction:column;}
    .mobile-tabs{display:block;margin:0 .5rem;}
    main[data-pane="Editor"]>aside,main[data-pane="Project"]>:not(.project),main[data-pane="Settings"]>:not(.inspector){display:none;}
    main.wide[data-pane="Settings"]>.work{display:block;}
    .appbar{padding:.4rem;gap:.3rem;}.actions{justify-content:flex-end}.status{font-size:.68rem;}
    .inspector,.instance-list{max-height:none;overflow:visible;}
  }

  main.coding{grid-template-columns:minmax(155px,185px) minmax(0,1fr)}
  .inline-playtest{display:block;width:100%;height:min(70dvh,48rem);border:0;background:#12121a}
  .playtest-toolbar{margin-bottom:.55rem}
  .work{display:grid;grid-template-rows:auto minmax(0,1fr);overflow:hidden;min-height:0}
  .author-panes[hidden]{display:none}
  .author-panes{display:grid;grid-template-columns:minmax(0,1fr);grid-template-rows:minmax(0,1fr);gap:.35rem;min-height:0}
  .code-pane,.map-pane{display:flex;flex-direction:column;min-width:0;min-height:0;overflow:hidden}
  .code-pane{contain:paint}
  .code-pane[hidden],.map-pane[hidden]{display:none}
  .aux-pane{min-width:0;min-height:0;overflow:auto;overscroll-behavior:contain}
  @media(max-width:1100px){
    main[data-pane]{display:flex;flex-direction:column;overflow:hidden}
    main[data-pane]>.work{display:grid;order:0}
    main:is([data-pane="Project"],[data-pane="Settings"])>.work{flex:0 0 auto}
    main:is([data-pane="Project"],[data-pane="Settings"]) .work>:not(nav){display:none}
    main[data-pane="Project"]>.project,main[data-pane="Settings"]>.inspector{order:1;overflow:auto;flex:1}
    main.wide[data-pane="Settings"]>.work{display:grid}
    .work{flex:1;min-height:0}
  }
</style>
