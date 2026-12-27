<script>
  import {initialScript} from '../src/schema.mjs';
  import {draftFile} from './recovery.js';
  import { onMount,tick,untrack } from 'svelte';
  import {nextConstantName} from '../src/script.mjs';
  const editorModule=mode=>mode==='text'?import('./text-editor.js'):import('./blocks.js');
  import Modal from './Modal.svelte';
  import RoutineEditor from './RoutineEditor.svelte';
  import CodePalette from './CodePalette.svelte';
  import {defaultLineLength,toTextSyntax,toWaffleSyntax} from './text-syntax.js';
  import {Ellipsis, FileCode, Maximize} from '@lucide/svelte';
  import {validateCollections} from '../src/collections.mjs';
  import {movementPreset} from '../src/movement-preset.mjs';
  import {formatScript,locations,parseScript} from '../src/wafflescript.mjs';
  let dialog=$state('');
  let preset=$state('platformer'),dynamic=$state(false),replaceLegacy=$state(false),dialogError=$state('');
  const endpoint=()=>selected?'./api/module/'+encodeURIComponent(selected):isGame?'./api/game-script':(isTile?'./api/tile-script/':isRoom?'./api/room-script/':'./api/script/')+encodeURIComponent(sprite);
  let textHost,textEditor,textModule,original,diskSource,lastDiskCheck=0,diskCheck=false;
  let activeIdentifier=$state.raw(null),renameName=$state(''),renameError=$state('');
  const lineLengthKey='gamewaffle.code-line-length';
  const validLineLength=value=>Number.isInteger(value)&&value>=40&&value<=240;
  function savedLineLength(){
    try{const value=Number(localStorage.getItem(lineLengthKey));if(validLineLength(value))return value;}catch{}
    return defaultLineLength;
  }
  let lineLength=savedLineLength(),nextLineLength=$state(lineLength);
  let { sprite, isRoom=false, isGame=false, isTile=false, title=sprite, tilePreview, tileScripts=[], roomScripts, entityScripts, modules=[], moduleName: selected='', onNewModule, onSelectFile, sprites, actorDefinition, animations, newActor, items, textKeys, localization, menus, references, actions, onBeforeSave, hasLegacyMovement, initialMovement, onMovementPreset, dirty = $bindable(false), status=$bindable(''), mode=$bindable('blocks'), onSave,onFileEdit,onNewEvent,onNewField,onRenameField } = $props();
  const baseFile=$derived(isGame?'game':(isTile?'tile:':isRoom?'room:':'entity:')+sprite);
  const currentFile=$derived(selected?'module:'+selected:baseFile);
  const registry=()=>({localization,staticOwner:baseFile,shaders:references.shaders,collections:validateCollections(references.collections),propertyAliases:references.propertyAliases,fonts:references.fontsLabels,events:references.eventsLabels,constants:references.gameConstants,moduleScript:Boolean(selected),gameScript:isGame&&!selected,tileScript:isTile&&!selected,roomScript:selected?undefined:isRoom||isGame,tiles:Object.fromEntries((references.tiles??[]).map(id=>[id,true])),sounds:Object.fromEntries(references.sounds.map(id=>[id,true])),sprites:Object.fromEntries(sprites.map(id=>[id,true])),items:Object.fromEntries(items.map(id=>[id,true])),controls:Object.fromEntries(actions.map(id=>[id,true])),text:Object.fromEntries(textKeys.map(id=>[id,true])),menus:Object.fromEntries(menus.map(id=>[id,true])),flags:Object.fromEntries(references.flags.map(id=>[id,true]))});
  let timer,pendingSave,editNumber=0,saving=$state(false);
  let draft,recovered=$state(false);
  function changed(){
    if(!ready)return;
    editNumber++;dirty=true;
    clearTimeout(timer);timer=setTimeout(flush,650);
    draft.write(mode==='text'?{mode,source:textEditor.source(),syntax:'braces'}:{mode,workspace:blockEditor.draft()});
  }
  let host, blockEditor=$state.raw(), blocksModule=$state.raw(), version=0;
  const categories=$derived(blocksModule?.blockCategories((isRoom||isGame)&&!selected,isGame&&!selected,isTile&&!selected,Boolean(selected))??[]);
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
  $effect(()=>{
    const args=[sprites,items,actions,animations,textKeys,menus,{...references,moduleNames:modules}];
    untrack(()=>blockEditor?.updateRegistry(...args));
  });
  let error=$state(''), errorNotice=$state(), ready=$state(false), busy=$state(false);
  export function reportSaveError(){
    if(!error)return '';
    errorNotice?.focus();
    return `${selected?selected+'.ws':title}: ${error}`;
  }
  $effect(()=>{status=recovered?'Recovered script draft':saving?'Saving script…':dirty?'Unsaved script':'';});
  function prepareBlocks(library){
    if(blockEditor)return;
    blocksModule=library;
    blockEditor=library.mountBlocks(host,changed,sprites,items,actions,animations,textKeys,menus,{...references,moduleNames:modules},(compact,index)=>{
      compactToolbox=compact;selectedCategory=index;
    },definition=>routineEditor=definition,routineModules,(isRoom||isGame)&&!selected,isGame?undefined:onNewEvent,
    onNewField,isGame&&!selected,isTile&&!selected,onRenameField,editTextField,Boolean(selected));
  }
  onMount(()=>{
    open();
    return ()=>{clearTimeout(timer);version++;importsRequest++;status='';blockEditor?.dispose();textEditor?.dispose();};
  });
  async function switchMode(next){
    if(mode===next || busy||!ready)return;
    const current=version, before=mode;
    busy=true;error='';
    try{
      if(pendingSave)await pendingSave;
      if(current!==version)return;
      if(next==='text'){
        const library=await editorModule(next);
        if(current!==version)return;
        const written=formatScript(blockEditor.save());
        const source=original?.source&&(!dirty||formatScript(original)===written)?original.source:written;
        mode=next;await tick();if(current!==version)return;
        textModule=library;
        textEditor=library.mountText(textHost,toTextSyntax(source),changed,selected,registry,trackIdentifier,openIdentifierRename);textEditor.focus();
      }else{
        const source=textEditor.source();
        const [unit,library]=await Promise.all([textModule.validateText(source,selected,registry()),editorModule(next)]);
        if(current!==version)return;
        mode=next;await tick();if(current!==version)return;
        prepareBlocks(library);
        unit.layout=original?.layout;blockEditor.load(unit);original=unit;
        textEditor.dispose();textEditor=null;
      }
    }catch(err){if(current===version){mode=before;error=err.message;}}finally{
      if(current===version){
        busy=false;
        if(dirty){clearTimeout(timer);timer=setTimeout(flush,650);}
      }
    }
  }
  async function readScript(url){
    if(!selected && newActor)return initialScript(actorDefinition);
    const response=await fetch(url);
    const data=await response.json();
    if(!response.ok)throw Error(data.error);
    return data;
  }
  async function open(discard=false){
    const current=++version, url=endpoint();
    ready=false;
    error='';
    try{
      draft??=draftFile(url,message=>error=message);
      const source=readScript(url), preferred=mode;
      // Read recovery and the script together; start only the chosen editor as soon as we know the mode.
      const recovery=discard?draft.write(null).then(()=>null):draft.read();
      const engine=recovery.then(async previous=>{
        if(current!==version)return;
        if(previous?.mode==='text'){
          const data=await source;
          const saved=data.source??formatScript(data);
          if(previous.source===(previous.syntax==='braces'?toTextSyntax(saved):saved)){void draft.write(null);previous=null;}
        }
        const next=previous?.mode??preferred;
        return {next,library:await editorModule(next),restored:previous};
      });
      const [data,loaded]=await Promise.all([source,engine]);
      if(current!==version)return;
      const {next,library,restored}=loaded;
      mode=next;
      await tick();if(current!==version)return;
      original=data;diskSource=data.source??formatScript(data);textEditor?.dispose();textEditor=null;activeIdentifier=null;
      recovered=!!restored;dirty=recovered;
      if(mode==='text'){
        textModule=library;
        const source=restored?.source??data.source??formatScript(data);
        textEditor=library.mountText(textHost,restored?.syntax==='braces'?source:toTextSyntax(source),changed,selected,registry,trackIdentifier,openIdentifierRename);
      }else{
        prepareBlocks(library);
        blockEditor.load(data);
        if(restored)blockEditor.restoreDraft(restored.workspace);
      }
      ready=true;
      if(recovered){clearTimeout(timer);timer=setTimeout(flush,650);}
    }catch(err){if(current===version)error=err.message;}
  }
  export async function refreshFromDisk(){
    if(!ready||busy||dirty||dialog||pendingSave||diskCheck||Date.now()-lastDiskCheck<900||newActor)return;
    const current=version,generation=editNumber;
    diskCheck=true;lastDiskCheck=Date.now();
    try{
      const data=await readScript(endpoint()),source=data.source??formatScript(data);
      if(current!==version||generation!==editNumber||busy||dirty||dialog||source===diskSource)return;
      if(mode==='text')textEditor.reload(toTextSyntax(source));
      else blockEditor.load(data);
      original=data;diskSource=source;error='';
    }catch{/* Keep the current script if the disk edit is incomplete. */}
    finally{diskCheck=false;}
  }
  async function chooseFile(picker){
    const next=picker.value;
    if(next===currentFile)return;
    picker.value=currentFile;
    const [kind,id]=next.split(':');
    await onSelectFile(kind,id);
  }
  export async function flush(){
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
    saving=true;
    const generation=editNumber;
    let source=null;
    try{
      source=mode==='text'?textEditor.source():null;
      const data=source!==null?await textModule.validateText(source,selected,registry()):blockEditor.save();
      if(source!==null)data.layout=original?.layout;
      else if(original?.source && formatScript(original)===formatScript(data))data.source=original.source;
      if(!await onBeforeSave())return false;
      if(!newActor){
        const disk=await readScript(endpoint());
        if((disk.source??formatScript(disk))!==diskSource)
          throw Error('This script changed on disk. Discard the draft to reload it.');
      }
      const result=await fetch(endpoint(),{method:'PUT',headers:{'Content-Type':'application/json'},body:JSON.stringify(data)});
      if(!result.ok)throw Error((await result.json()).error);
      const saved=await result.json();
      onFileEdit(saved.edit,'script edit in '+(selected||sprite));original={...data,source:saved.source};
      diskSource=saved.source??formatScript(data);
      if(!selected)await onSave(sprite,isRoom,isGame,data,isTile,saved.roomAuthoring,saved.path);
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
        const source=textEditor.source(),unit=parseScript(toWaffleSyntax(source).source);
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
  function addMovement(){
    try{
      const stack=movementPreset(preset,references.pixelUnits),unit=parseScript('on tick\n'+stack+'end');
      if(mode==='text'){
        const current=toWaffleSyntax(textEditor.source()).source;
        const source=dynamic?dynamicBody(current):current;
        parseScript(source);
        const tick=/^\s*on tick(?:[ \t]*#[^\n]*)?[ \t]*\r?$/m.exec(source);
        if(tick){
          const lineEnd=source.indexOf('\n',tick.index+tick[0].length);
          textEditor.replace(toTextSyntax(source.slice(0,lineEnd+1)+stack+source.slice(lineEnd+1)));
        }else textEditor.replace(toTextSyntax(source+(source.endsWith('\n')?'':'\n')+'on tick\n'+stack+'end\n'));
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
        blockEditor.load(data);
        changed();
      }
      onMovementPreset({replaceLegacy});
      dialog='';
    }catch(err){dialogError=err.message;}
  }
  function trackIdentifier(token){activeIdentifier=token;}
  function openIdentifierRename(){
    if(!activeIdentifier?.rename)return;
    renameName=activeIdentifier.name;renameError='';dialog='rename-identifier';
  }
  function closeIdentifierRename(){dialog='';textEditor?.focus();}
  function renameIdentifier(event){
    event.preventDefault();
    try{textEditor.rename(renameName.trim());closeIdentifierRename();}
    catch(err){renameError=err.message;}
  }
  async function copyIdentifier(){
    if(!activeIdentifier)return;
    try{await navigator.clipboard.writeText(activeIdentifier.code);}
    catch{textEditor?.selectIdentifier();document.execCommand('copy');}
  }
  function formatText(){
    try{textEditor.format(lineLength);error='';}catch(err){error=err.message;}
  }
  function saveFormatterSettings(event){
    event.preventDefault();
    if(!validLineLength(nextLineLength))return;
    lineLength=nextLineLength;
    try{localStorage.setItem(lineLengthKey,String(lineLength));}catch{}
    dialog='';
  }
  function createTextResource(){
    const editor=textEditor,current=version;
    references.openNewTextResource?.(key=>{
      if(current===version&&mode==='text'&&editor===textEditor)editor.insertSnippet({code:'text.'+key});
    });
  }
  const paletteScope=$derived({roomScript:!selected&&(isRoom||isGame),gameScript:!selected&&isGame,tileScript:!selected&&isTile,
    moduleScript:Boolean(selected),inertTile:references.inertTile});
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
        <select aria-label="Script file" title={selected?selected+'.ws':title} value={currentFile}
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
            {#each modules as name}<option value={'module:'+name}>{name}.ws</option>{/each}
          </optgroup>{/if}
        </select>
      </div>
      {#if compactToolbox && mode==='blocks'}
        <select class="category-picker" aria-label="Block category" value={String(selectedCategory)} disabled={!ready||busy}
          onchange={event=>blockEditor.selectCategory(Number(event.currentTarget.value))}>
          <option value="-1">Add block</option>
          {#each categories as category,index}<option value={String(index)}>{category}</option>{/each}
        </select>
      {/if}
      <div class="edit-tools">
        <div class="view-switch" role="group" aria-label="Script view">
          <button aria-pressed={mode==='blocks'} disabled={!ready||busy} onclick={()=>switchMode('blocks')}>Blocks</button>
          <button aria-pressed={mode==='text'} disabled={!ready||busy} onclick={()=>switchMode('text')}>Text</button>
        </div>
        {#if mode==='blocks'}
          <button class="icon-button" aria-label="Fit blocks" title="Fit blocks" disabled={!ready||busy} onclick={()=>blockEditor.fit()}><Maximize/></button>
        {/if}
        <details class="script-menu" bind:this={scriptMenu}
          onfocusout={event=>{if(!scriptMenu.contains(event.relatedTarget))closeScriptMenu();}}>
          <summary bind:this={menuTrigger} aria-label="Script actions" title="Script actions"><Ellipsis size={18}/></summary>
          <div class="command-list card">
            {#if mode==='blocks'}<button disabled={!ready||busy} onclick={()=>{closeScriptMenu(true);blockEditor.autoFormat();}}>Auto-format blocks</button>
            {:else}
              <button disabled={!ready||busy} onclick={()=>{closeScriptMenu();formatText();}}>Format code</button>
              <button disabled={!ready||busy} onclick={()=>{closeScriptMenu(true);nextLineLength=lineLength;dialog='formatter';}}>Formatter settings…</button>
              <button disabled={!ready||busy} onclick={()=>{closeScriptMenu();textEditor.normalize();}}>Use underscores in identifiers</button>
            {/if}
            <button onclick={()=>{closeScriptMenu(true);onNewEvent();}}>New event…</button>
            <button disabled={!ready||busy} onclick={()=>{closeScriptMenu(true);addConstant();}}>Add constant</button>
            <button disabled={dirty||busy} onclick={()=>{closeScriptMenu(true);onNewModule();}}>New module…</button>
            {#if !selected&&!isRoom&&!isGame&&!isTile}<button disabled={!ready||busy} onclick={()=>{closeScriptMenu(true);chooseMovement();}}>Movement preset…</button>{/if}
            {#if dirty}<button disabled={busy||saving} onclick={()=>{closeScriptMenu(true);clearTimeout(timer);dialog='discard';}}>Discard draft…</button>{/if}
          </div>
        </details>
      </div>
    </div>
  </header>
  {#if error}<p class="error" role="alert" tabindex="-1" bind:this={errorNotice}>{error}</p>
  {:else if !ready}<p class="empty" role="status">Loading code editor…</p>{/if}
  <div inert={busy||!ready} hidden={mode!=='blocks'} class="workspace block-workspace" bind:this={host}></div>
  <div inert={busy||!ready} hidden={mode!=='text'} class="workspace text-workspace">
    {#if mode==='text'}
      <CodePalette scope={paletteScope} disabled={busy||!ready} onInsert={row=>textEditor?.insertSnippet(row)}
        onResource={references.openNewTextResource?createTextResource:undefined}/>
    {/if}
    <div class="text-column">
      {#if mode==='text'&&ready&&activeIdentifier}
        <div class="identifier-actions" role="group" aria-label="Identifier actions">
          <code title={activeIdentifier.code}>{activeIdentifier.code}</code>
          <button onclick={copyIdentifier}>Copy identifier</button>
          {#if activeIdentifier.rename}<button onclick={openIdentifierRename}>Rename…</button>{/if}
        </div>
      {/if}
      <div class="text-host" bind:this={textHost}></div>
    </div>
  </div>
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
{:else if dialog==='formatter'}
  <Modal title="Formatter settings" onClose={()=>dialog=''}>
    <form onsubmit={saveFormatterSettings}>
      <label>Maximum line length<input type="number" min="40" max="240" step="1" required bind:value={nextLineLength}></label>
      <div class="dialog-actions"><button type="button" onclick={()=>dialog=''}>Cancel</button><button class="primary" disabled={!validLineLength(nextLineLength)}>Save</button></div>
    </form>
  </Modal>
{:else if dialog==='rename-identifier'}
  <Modal title="Rename identifier" onClose={closeIdentifierRename}>
    <form onsubmit={renameIdentifier}>
      <label>Identifier name<input maxlength="64" required bind:value={renameName}></label>
      {#if renameError}<p class="error" role="alert">{renameError}</p>{/if}
      <div class="dialog-actions"><button type="button" onclick={closeIdentifierRename}>Cancel</button><button class="primary">Rename</button></div>
    </form>
  </Modal>
{:else if dialog==='discard'}
  <Modal title="Discard Script Draft" {busy} onClose={closeDiscard}>
    <p>Discard the unsaved changes to {selected||sprite}?</p>
    <div class="dialog-actions"><button disabled={busy} onclick={closeDiscard}>Keep editing</button>
      <button class="primary" disabled={busy} onclick={()=>{dialog='';open(true);}}>Discard draft</button></div>
  </Modal>
{/if}
{#if routineEditor}
  <RoutineEditor definition={routineEditor} onClose={()=>routineEditor=null} onApply={(name,parameters)=>{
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
  .text-workspace{display:grid;grid-template-columns:clamp(8rem,23%,15rem) minmax(0,1fr)}
  .text-column{display:flex;flex-direction:column;min-width:0;min-height:0;position:relative}
  .text-host{flex:1;min-width:0;min-height:0;overflow:hidden}
  .identifier-actions{position:absolute;inset:auto .65rem .5rem .65rem;z-index:2;display:flex;gap:.25rem;
    align-items:center;min-width:0;padding:.2rem .35rem;background:#181825;border:1px solid var(--line)}
  .identifier-actions code{flex:1;min-width:0;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;color:#cdd6f4}
  .identifier-actions button{flex:none}
  .block-workspace :global(.gw-detached){opacity:.55}
  .block-workspace :global(.gw-block-selected){opacity:1}
  .block-workspace :global(.gw-block-selected>.blocklyPath){stroke:#89dceb;stroke-width:3px}
  .block-workspace :global(.blocklyScrollbarHorizontal){display:none}
  .block-workspace :global(.blocklyToolboxCategory){margin:1px 0;padding-inline-end:.35rem}
  .block-workspace :global(.blocklyToolboxCategoryLabel){font-size:.75rem;font-weight:600}
  .category-picker{flex:0 1 auto;width:auto;max-width:100%}
  .error{flex:0 1 auto;overflow:auto;max-height:5rem;padding:0 .6rem .4rem}
</style>
