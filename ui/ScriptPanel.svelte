<script>
  import {initialScript} from '../src/schema.mjs';
  import {draftFile} from './recovery.js';
  import { onMount,tick } from 'svelte';
  import { blockCategories, mountBlocks, nextConstantName } from './blocks.js';
  import {mountText} from './text-editor.js';
  import {scriptJob} from './script-worker-client.js';
  import Modal from './Modal.svelte';
  import RoutineEditor from './RoutineEditor.svelte';
  import {Ellipsis, FileCode, Maximize} from '@lucide/svelte';
  import {validateCollections} from '../src/collections.mjs';
  import {movementPreset} from '../src/movement-preset.mjs';
  import {formatScript,locations,parseScript} from '../src/wafflescript.mjs';
  let dialog=$state('');
  let preset=$state('platformer'),dynamic=$state(false),replaceLegacy=$state(false),dialogError=$state('');
  const endpoint=()=>selected?'./api/module/'+encodeURIComponent(selected):isGame?'./api/game-script':(isTile?'./api/tile-script/':isRoom?'./api/room-script/':'./api/script/')+encodeURIComponent(sprite);
  let textHost,textEditor,original;
  let { sprite, isRoom=false, isGame=false, isTile=false, title=sprite, tilePreview, tileScripts=[], roomScripts, entityScripts, modules=[], moduleName: selected='', onNewModule, onSelectFile, sprites, actorDefinition, animations, newActor, items, textKeys, localization, menus, references, actions, onBeforeSave, hasLegacyMovement, initialMovement, onMovementPreset, dirty = $bindable(false), status=$bindable(''), mode=$bindable('blocks'), onSave,onFileEdit,onNewEvent,onNewField,onRenameField } = $props();
  const baseFile=$derived(isGame?'game':(isTile?'tile:':isRoom?'room:':'entity:')+sprite);
  const currentFile=$derived(selected?'module:'+selected:baseFile);
  const registry=()=>({localization,v3:references.v3,moduleTypes:references.moduleTypes,staticOwner:baseFile,shaders:references.shaders,collections:validateCollections(references.collections),propertyAliases:references.propertyAliases,fonts:references.fontsLabels,events:references.eventsLabels,constants:references.gameConstants,moduleScript:Boolean(selected),gameScript:isGame&&!selected,tileScript:isTile&&!selected,roomScript:selected?undefined:isRoom||isGame,tiles:Object.fromEntries((references.tiles??[]).map(id=>[id,true])),sounds:Object.fromEntries(references.sounds.map(id=>[id,true])),sprites:Object.fromEntries(sprites.map(id=>[id,true])),items:Object.fromEntries(items.map(id=>[id,true])),controls:Object.fromEntries(actions.map(id=>[id,true])),text:Object.fromEntries(textKeys.map(id=>[id,true])),menus:Object.fromEntries(menus.map(id=>[id,true])),flags:Object.fromEntries(references.flags.map(id=>[id,true]))});
  let timer,draftTimer,pendingSave,editNumber=0,saving=$state(false);
  let draft,recovered=$state(false);
  function changed(){
    if(!ready)return;
    editNumber++;dirty=true;
    clearTimeout(timer);timer=setTimeout(flush,650);
    if(!draftTimer)draftTimer=setTimeout(captureDraft,0);
  }
  function captureDraft(){
    clearTimeout(draftTimer);draftTimer=undefined;
    if(ready&&dirty&&draft)draft.write(mode!=='blocks'?{mode,source:textEditor.source()}:{mode,workspace:blockEditor.draft()});
  }
  let host, blockEditor=$state.raw(), version=0;
  let compactToolbox=$state(false), selectedCategory=$state(-1), routineEditor=$state.raw(null);
  let textFieldEdit=$state.raw(null),fieldText=$state('');
  function editTextField(value,apply){
    fieldText=value.replace(/\\+n/g,match=>'\\'+match);
    textFieldEdit=apply;
  }
  function saveTextField(event){
    event.preventDefault();
    textFieldEdit(fieldText.replace(/(\\+)n/g,(_,slashes)=>slashes.length===1?'\n':slashes.slice(1)+'n'));
    textFieldEdit=null;
  }
  let importsRequest=0;
  async function routineModules(imports){
    const current=++importsRequest;
    if(!imports.length){blockEditor?.setRoutineModules({});return;}
    try{
      const response=await fetch('./api/modules',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({imports})});
      const modules=await response.json();
      if(current===importsRequest&&response.ok)blockEditor?.setRoutineModules(modules);
    }catch{}
  }
  $effect(()=>{blockEditor?.updateRegistry(sprites,items,actions,animations,textKeys,menus,{...references,moduleName:selected,moduleNames:modules});});
  let error=$state(''), errorNotice=$state(), ready=$state(false), busy=$state(false);
  export function reportSaveError(){
    if(!error)return '';
    errorNotice?.focus();
    return `${selected?selected+(references.v3?'.as':'.ws'):title}: ${error}`;
  }
  $effect(()=>{status=recovered?'Recovered script draft':saving?'Saving script…':dirty?'Unsaved script':'';});
  function ensureBlocks(){
    if(blockEditor)return;
    blockEditor=mountBlocks(host,changed,sprites,items,actions,animations,textKeys,menus,{...references,moduleName:selected,moduleNames:modules},(compact,index)=>{
      compactToolbox=compact;selectedCategory=index;
    },definition=>routineEditor=definition,routineModules,isRoom||isGame,isGame?undefined:onNewEvent,
    onNewField,isGame,isTile,onRenameField,editTextField);
  }
  const painted=()=>new Promise(resolve=>requestAnimationFrame(()=>setTimeout(resolve,0)));
  onMount(()=>{
    open(sprite);
    return ()=>{clearTimeout(timer);if(draftTimer)captureDraft();version++;importsRequest++;status='';blockEditor?.dispose();textEditor?.dispose();};
  });
  function validation(source){
    return scriptJob('validate',{source,moduleName:selected,registry:$state.snapshot(registry()),original,v3:mode==='v3'});
  }
  async function validateCurrent(source){return (await validation(source)).unit;}
  function sourceFor(unit,view){
    return scriptJob('format',{unit,moduleName:selected,v3:view==='v3'});
  }
  function mountCurrent(source){
    return mountText(textHost,source,changed,selected,registry,{
      v3:mode==='v3',validate:validation
    });
  }
  async function switchMode(next){
    if(mode===next || busy)return;
    const generation=version;
    if(draftTimer)captureDraft();
    busy=true;error='';
    try{
      if(pendingSave)await pendingSave;
      const unit=mode==='blocks'?blockEditor.save():await validateCurrent(textEditor.source());
      if(mode!=='blocks')unit.layout=original?.layout;
      if(mode==='blocks'&&original){if(references.v3)unit.v3Source=original.v3Source;else if(original.source&&await scriptJob('match-source',{first:original,second:unit}))unit.source=original.source;}
      const source=next==='blocks'?null:await sourceFor(unit,next);
      if(generation!==version)return;
      original=references.v3?unit:{...unit,source:mode==='text'?textEditor.source():unit.source??formatScript(unit)};
      textEditor?.dispose();textEditor=null;
      mode=next;
      if(next==='blocks'){await tick();await painted();if(generation!==version)return;ensureBlocks();await blockEditor.load(unit);if(generation!==version)return;}
      else {await tick();if(generation!==version)return;textEditor=mountCurrent(source);textEditor.focus();}
    }catch(err){error=err.message;}finally{
      busy=false;
      if(generation===version&&dirty){clearTimeout(timer);timer=setTimeout(flush,650);}
    }
  }
  async function open(id,discard=false){
    const current=++version;
    ready=false;
    error='';
    try{
      let data=initialScript(actorDefinition);
      if(selected || !newActor){
        const response=await fetch(endpoint());
        const bytes=await response.arrayBuffer();
        data=await scriptJob('json',{bytes},[bytes]);
        if(!response.ok)throw Error(data.error);
      }
      if(current!==version)return;
      draft=draftFile(endpoint(),message=>error=message);
      let previous=discard?(await draft.write(null),null):await draft.read();
      if(current!==version)return;
      if(previous?.mode==='text' && previous.source===(data.source??formatScript(data))){
        await draft.write(null);previous=null;
      }
      if(references.v3){data=await scriptJob('normalize',{unit:data});if(current!==version)return;if(mode==='text')mode='v3';}
      original=data;textEditor?.dispose();textEditor=null;
      recovered=!!previous;dirty=recovered;
      mode=previous?.mode??mode;
      if(references.v3&&mode==='text')mode='v3';
      if(mode!=='blocks'){
        let source;
        try{source=previous?.source??await sourceFor(data,mode);}catch(err){mode='blocks';error=err.message;}
        await tick();if(current!==version)return;
        if(mode!=='blocks')textEditor=mountCurrent(source);
      }
      if(mode==='blocks'){
        await tick();await painted();if(current!==version)return;
        ensureBlocks();
        blockEditor.setRoomContext((isRoom||isGame)&&!selected,isGame&&!selected,isTile&&!selected,Boolean(selected));
        await blockEditor.load(data);if(current!==version)return;
        if(previous)blockEditor.restoreDraft(previous.workspace);
      }
      ready=true;
      if(recovered){clearTimeout(timer);timer=setTimeout(flush,650);}
    }catch(err){if(current===version)error=err.message;}
  }
  async function chooseFile(picker){
    const next=picker.value;
    if(next===currentFile)return;
    picker.value=currentFile;
    const [kind,id]=next.split(':');
    await onSelectFile(kind,id);
  }
  export async function flush(){
    if(dirty&&!ready)return false;
    while(ready&&dirty){
      clearTimeout(timer);
      if(!pendingSave){
        if(busy){await tick();return false;}
        pendingSave=save().finally(()=>pendingSave=null);
      }
      if(!await pendingSave)return false;
    }
    return true;
  }
  async function save(){
    if(draftTimer)captureDraft();
    saving=true;
    const generation=editNumber;
    let source=null;
    try{
      source=mode!=='blocks'?textEditor.source():null;
      const data=source!==null?await validateCurrent(source):blockEditor.save();
      if(source!==null)data.layout=original?.layout;
      if(references.v3){
        if(source===null)data.v3Source=original?.v3Source;
        const path=selected?'scripts/modules/'+selected+'.as':'scripts/editor.as';
        Object.assign(data,await scriptJob('document',{path,unit:data}));
      }else if(source!==null)data.source=source;
      else if(original?.source && await scriptJob('match-source',{first:original,second:data}))data.source=original.source;
      if(!await onBeforeSave())return false;
      const result=await fetch(endpoint(),{method:'PUT',headers:{'Content-Type':'application/json'},body:await scriptJob('stringify',{value:data})});
      if(!result.ok)throw Error((await result.json()).error);
      const saved=await result.json();
      onFileEdit(saved.edit,'script edit in '+(selected||sprite));original=references.v3?{...data,v3Source:saved.source??data.v3Source}:{...data,source:saved.source};
      await onSave(sprite,isRoom,isGame,data,isTile,saved.roomAuthoring,saved.path,selected);
      error='';
      if(generation===editNumber){dirty=false;recovered=false;await draft.write(null);}
      return true;
    }catch(err){
      const line=source!=null&&Number.isInteger(err.from)?source.slice(0,err.from).split('\n').length:null;
      error=(line==null?'':`Line ${line}: `)+err.message;
      return false;
    }finally{saving=false;}
  }
  function closeDiscard(){
    dialog='';
    if(dirty)timer=setTimeout(flush,650);
  }
  function addConstant(){
    try{
      if(mode==='blocks')blockEditor.addConstant();
      else{
        const source=textEditor.source(),unit=parseScript(source);
        const name=nextConstantName(Object.keys({...references.gameConstants,...unit.constants}));
        textEditor.replace('const '+name+' = 0\n\n'+source);
      }
      error='';
    }catch(err){error=err.message;}
  }
  function chooseMovement(){
    preset=initialMovement;
    dynamic=!actorDefinition.physics?.mode || actorDefinition.physics.mode==='none';
    replaceLegacy=hasLegacyMovement;
    dialogError='';dialog='movement';
  }
  function dynamicBody(source){
    const init=parseScript(source).events.init;
    const group=init?.[0]?.op==='init_properties'?init[0]:null;
    const mode=group?.body.find(block=>block.op==='init_property'&&block.name==='mode');
    const property='property mode = "dynamic"';
    if(mode){
      const {from,to}=locations.get(mode);
      return source.slice(0,from)+property+source.slice(to);
    }
    if(group){
      const start=source.indexOf('\n',locations.get(group).from)+1;
      return source.slice(0,start)+'    '+property+'\n'+source.slice(start);
    }
    const groupText='  init_properties\n    '+property+'\n  end\n';
    const header=/^[ \t]*on[ \t]+init\b[^\n]*\n/m.exec(source);
    if(!header)return source.trimEnd()+'\n\non init\n'+groupText+'end\n';
    const start=header.index+header[0].length;
    return source.slice(0,start)+groupText+source.slice(start);
  }
  async function addMovement(){
    if(busy)return;
    busy=true;
    try{
      const stack=movementPreset(preset,references.pixelUnits),unit=parseScript('on tick\n'+stack+'end');
      if(mode==='text'){
        const source=dynamic?dynamicBody(textEditor.source()):textEditor.source();
        parseScript(source);
        const tick=/^\s*on tick(?:[ \t]*#[^\n]*)?[ \t]*\r?$/m.exec(source);
        if(tick){
          const lineEnd=source.indexOf('\n',tick.index+tick[0].length);
          textEditor.replace(source.slice(0,lineEnd+1)+stack+source.slice(lineEnd+1));
        }else textEditor.replace(source+(source.endsWith('\n')?'':'\n')+'on tick\n'+stack+'end\n');
      }else{
        const data=blockEditor.save();
        if(dynamic){
          const init=data.events.init??=[];
          if(init[0]?.op!=='init_properties')init.unshift({op:'init_properties',body:[]});
          const mode=init[0].body.find(block=>block.op==='init_property'&&block.name==='mode');
          if(mode)mode.value='dynamic';
          else init[0].body.unshift({op:'init_property',name:'mode',value:'dynamic'});
        }
        data.events.tick=[...unit.events.tick,...(data.events.tick??[])];
        await blockEditor.load(data);
        changed();
      }
      onMovementPreset({replaceLegacy});
      dialog='';
    }catch(err){dialogError=err.message;}finally{busy=false;}
  }
  let scriptMenu=$state(), menuTrigger=$state();
  function closeScriptMenu(restoreFocus=false){
    if(!scriptMenu?.open)return;
    scriptMenu.open=false;
    if(restoreFocus)menuTrigger?.focus({preventScroll:true});
  }
  function scriptMenuKeys(event){
    if(!scriptMenu?.open)return;
    if(event.key==='Escape'){
      event.preventDefault();closeScriptMenu(true);return;
    }
    if(!['ArrowDown','ArrowUp','Home','End'].includes(event.key))return;
    const actions=[...scriptMenu.querySelectorAll('button:not(:disabled)')];
    if(!actions.length)return;
    event.preventDefault();
    const index=actions.indexOf(document.activeElement);
    const next=event.key==='Home'?0:event.key==='End'?actions.length-1:
      index<0?(event.key==='ArrowDown'?0:actions.length-1):
      (index+(event.key==='ArrowDown'?1:-1)+actions.length)%actions.length;
    actions[next].focus();
  }
</script>
<svelte:window onpointerdown={event=>{if(!scriptMenu?.contains(event.target))closeScriptMenu();}}
  onkeydown={event=>{if(scriptMenu?.contains(event.target))scriptMenuKeys(event);}}/>
<section class="card script-editor">
  <header class="script-header">
    <div class="script-tools">
      <div class="file-picker">
        {#if isTile&&!selected&&tilePreview}
          <img class="tile-script-preview" src={tilePreview} alt={'Preview of '+title} width="36" height="36">
        {:else}
          <FileCode size={16} aria-hidden="true"/>
        {/if}
        <select aria-label="Script file" title={selected?selected+(references.v3?'.as':'.ws'):title} value={currentFile}
          disabled={!ready||busy} onchange={event=>chooseFile(event.currentTarget)}>
          <option value="game">Game script</option>
          {#if roomScripts.length}<optgroup label="Room scripts">
            {#each roomScripts as {id,title}}<option value={'room:'+id}>{title} · Room script</option>{/each}
          </optgroup>{/if}
          {#if entityScripts.length}<optgroup label="Entity scripts">
            {#each entityScripts as {id,title}}<option value={'entity:'+id}>{title}</option>{/each}
          </optgroup>{/if}
          {#if tileScripts.length}<optgroup label="Tile scripts">
            {#each tileScripts as {id,title}}<option value={'tile:'+id}>{title}</option>{/each}
          </optgroup>{/if}
          {#if modules.length}<optgroup label="Modules">
            {#each modules as name}<option value={'module:'+name}>{name}{references.v3?'.as':'.ws'}</option>{/each}
          </optgroup>{/if}
        </select>
      </div>
      {#if compactToolbox && mode==='blocks'}
        <select class="category-picker" aria-label="Block category" value={String(selectedCategory)} disabled={!ready||busy}
          onchange={event=>blockEditor.selectCategory(Number(event.currentTarget.value))}>
          <option value="-1">Add block</option>
          {#each blockCategories((isRoom||isGame)&&!selected,isGame&&!selected,isTile&&!selected,Boolean(selected)) as category,index}<option value={String(index)}>{category}</option>{/each}
        </select>
      {/if}
      <div class="edit-tools">
        <div class="view-switch" role="group" aria-label="Script view">
          <button aria-pressed={mode==='blocks'} disabled={!ready||busy} onclick={()=>switchMode('blocks')}>Blocks</button>
          {#if references.v3}<button aria-pressed={mode==='v3'} disabled={!ready||busy} onclick={()=>switchMode('v3')}>AssemblyScript</button>{:else}<button aria-pressed={mode==='text'} disabled={!ready||busy} onclick={()=>switchMode('text')}>Text</button>{/if}
        </div>
        {#if mode==='blocks'}
          <button class="icon-button" aria-label="Fit blocks" title="Fit blocks" disabled={!ready||busy} onclick={()=>blockEditor.fit()}><Maximize/></button>
        {/if}
        <details class="script-menu" bind:this={scriptMenu}
          onfocusout={event=>{if(!scriptMenu.contains(event.relatedTarget))closeScriptMenu();}}>
          <summary bind:this={menuTrigger} aria-label="Script actions" title="Script actions"><Ellipsis size={18}/></summary>
          <div class="command-list card">
            {#if mode==='blocks'}<button disabled={!ready||busy} onclick={()=>{closeScriptMenu(true);blockEditor.autoFormat();}}>Auto-format blocks</button>{/if}
            <button onclick={()=>{closeScriptMenu(true);onNewEvent();}}>New event…</button>
            <button disabled={!ready||busy||mode==='v3'} onclick={()=>{closeScriptMenu(true);addConstant();}}>Add constant</button>
            <button disabled={dirty||busy} onclick={()=>{closeScriptMenu(true);onNewModule();}}>New module…</button>
            {#if !selected&&!isRoom&&!isGame&&!isTile}<button disabled={!ready||busy||mode==='v3'} onclick={()=>{closeScriptMenu(true);chooseMovement();}}>Movement preset…</button>{/if}
            {#if dirty}<button disabled={busy||saving} onclick={()=>{closeScriptMenu(true);clearTimeout(timer);dialog='discard';}}>Discard draft…</button>{/if}
          </div>
        </details>
      </div>
    </div>
  </header>
  {#if error}<p class="error" role="alert" tabindex="-1" bind:this={errorNotice}>{error}</p>{/if}
  {#if !ready&&!error}<p role="status" class="empty">Loading script…</p>{:else if busy}<p role="status" class="empty">Preparing script view…</p>{/if}
  <div inert={busy||!ready} style:visibility={ready?'visible':'hidden'} hidden={mode!=='blocks'} class="workspace block-workspace" bind:this={host}></div>
  <div inert={busy||!ready} style:visibility={ready?'visible':'hidden'} hidden={mode==='blocks'} class="workspace" bind:this={textHost}></div>
</section>
{#if dialog==='movement'}
  <Modal title="Add Movement Blocks" {busy} onClose={()=>dialog=''}>
    <form onsubmit={event=>{event.preventDefault();addMovement();}}>
      <label>Movement<select bind:value={preset}><option value="platformer">Platformer</option><option value="top_down">Top-down</option></select></label>
      <p>The preset inserts editable input and movement blocks at the start of On tick.</p>
      <label class="check"><input type="checkbox" bind:checked={dynamic}> Set the entity’s body to Dynamic</label>
      {#if hasLegacyMovement}<label class="check"><input type="checkbox" bind:checked={replaceLegacy}> Turn off legacy movement on this entity’s instances</label>{/if}
      {#if dialogError}<p class="error" role="alert">{dialogError}</p>{/if}
      <div class="dialog-actions"><button type="button" onclick={()=>dialog=''}>Cancel</button><button class="primary">Add blocks</button></div>
    </form>
  </Modal>
{:else if dialog==='discard'}
  <Modal title="Discard Script Draft" {busy} onClose={closeDiscard}>
    <p>Discard the unsaved changes to {selected||sprite}?</p>
    <div class="dialog-actions"><button disabled={busy} onclick={closeDiscard}>Keep editing</button>
      <button class="primary" disabled={busy} onclick={()=>{dialog='';clearTimeout(draftTimer);draftTimer=undefined;open(sprite,true);}}>Discard draft</button></div>
  </Modal>
{/if}
{#if routineEditor}
  <RoutineEditor instanceEnabled={Boolean(selected&&references.v3)} definition={routineEditor} onClose={()=>routineEditor=null} onApply={(name,parameters)=>{
    blockEditor.editRoutine(routineEditor.id,name,parameters);routineEditor=null;
  }}/>
{/if}
{#if textFieldEdit}
  <Modal title="Edit text" onClose={()=>textFieldEdit=null}>
    <form onsubmit={saveTextField}>
      <label>Text<textarea rows="7" bind:value={fieldText}></textarea></label>
      <div class="dialog-actions">
        <button type="button" onclick={()=>textFieldEdit=null}>Cancel</button>
        <button class="primary">Save text</button>
      </div>
    </form>
  </Modal>
{/if}
<style>
  .script-editor{display:flex;flex-direction:column;flex:1;min-height:0}
  .block-workspace :global(.blocklyToast[data-toast-id="copiedHint"]){display:none}
  .script-header{padding:.38rem;position:relative;z-index:4}
  .script-tools,.edit-tools,.file-picker,.view-switch{display:flex;align-items:center;min-width:0}
  .script-tools{gap:.45rem;justify-content:space-between;flex-wrap:wrap}
  .edit-tools{gap:.25rem;flex:none;margin-inline-start:auto}
  .file-picker{position:relative;flex:1 1 7rem;gap:.3rem;color:var(--muted)}
  .file-picker select{width:100%}
  .tile-script-preview{flex:none;object-fit:contain;image-rendering:pixelated;border:1px solid var(--line);background:var(--well)}
  .view-switch{gap:0}
  .view-switch button+button{margin-inline-start:-1px}
  .view-switch button[aria-pressed=true]{position:relative;background:#313244}
  .script-menu{position:relative}
  .script-menu summary{list-style:none;display:grid;place-items:center;box-sizing:border-box;width:var(--control-height);height:var(--control-height);
    border:1px solid var(--line);cursor:pointer}
  .script-menu summary::-webkit-details-marker{display:none}
  .script-menu[open] summary,.script-menu summary:hover{border-color:var(--accent)}
  .command-list{position:absolute;inset-block-start:calc(100% + .25rem);inset-inline-end:0;min-width:10rem;padding:.25rem;
    display:grid;gap:.2rem;box-shadow:0 4px 12px #0008}
  .command-list button{border-color:transparent}
  .workspace{flex:1 1 0;width:100%;min-height:0;overflow:hidden;border-top:1px solid var(--line)}
  .workspace[hidden]{display:none}
  .block-workspace :global(.gw-detached){opacity:.55}
  .block-workspace :global(.gw-block-selected){opacity:1}
  .block-workspace :global(.gw-block-selected>.blocklyPath){stroke:#89dceb;stroke-width:3px}
  .block-workspace :global(.blocklyScrollbarHorizontal){display:none}
  .block-workspace :global(.blocklyToolboxCategory){margin:1px 0;padding-inline-end:.35rem}
  .block-workspace :global(.blocklyToolboxCategoryLabel){font-size:.75rem;font-weight:600}
  .category-picker{flex:0 1 auto;width:auto;max-width:100%}
  .error{flex:0 1 auto;overflow:auto;max-height:5rem;padding:0 .6rem .4rem}
</style>
