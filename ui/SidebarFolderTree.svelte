<script>
  import {ChevronRight,Folder,FolderPlus,Ellipsis} from '@lucide/svelte';
  let {entries,folders,query,onMove,onNewFolder,onDrop,children}=$props();
  let expanded=$state(new Set());
  let dragging=$state(null), destination=$state(null);
  const dragType='application/x-gamewaffle-sidebar';
  const searching=$derived(Boolean(query.trim()));
  function toggle(path){
    const next=new Set(expanded);
    if(next.has(path))next.delete(path);else next.add(path);
    expanded=next;
  }
  function dragStart(event, item){
    dragging=item;
    event.dataTransfer.setData(dragType,JSON.stringify(item));
    event.dataTransfer.effectAllowed=event.dataTransfer.effectAllowed==='copy'?'copyMove':'move';
  }
  function dragEnd(){
    dragging=destination=null;
  }
  function accepts(path){
    return dragging && dragging.parent!==path
      && (!dragging.folder || (path!==dragging.id&&!path.startsWith(dragging.id+'/')));
  }
  function dragOver(event,path){
    if(!accepts(path)||!Array.from(event.dataTransfer.types).includes(dragType))return;
    event.preventDefault();
    event.dataTransfer.dropEffect='move';
    destination=path;
  }
  function drop(event,path){
    if(!accepts(path)||!event.dataTransfer.getData(dragType))return;
    event.preventDefault();
    const moved=onDrop(dragging,path);
    if(moved&&path&&!expanded.has(path))toggle(path);
    dragEnd();
  }

  const tree=$derived.by(()=>{
    const root={folders:new Map(),entries:[]};
    function at(path){
      let node=root;
      for(const name of path.split('/').filter(Boolean)){
        if(!node.folders.has(name))node.folders.set(name,{folders:new Map(),entries:[]});
        node=node.folders.get(name);
      }
      return node;
    }
    const search=query.trim().toLowerCase();
    if(!search)for(const path of folders)at(path);
    for(const entry of entries)
      if(!search||(entry.text+' '+entry.folder).toLowerCase().includes(search))
        at(entry.folder).entries.push(entry);
    return root;
  });
</script>

{#snippet branch(node,parent)}
  {#each [...node.folders].sort(([a],[b])=>a.localeCompare(b)) as [name,child] (name)}
    {@const path=parent?parent+'/'+name:name}
    {@const open=searching||expanded.has(path)}
    <div class="tree-row" class:drop-target={destination===path} role="group" draggable="true"
      ondragstart={event=>dragStart(event,{id:path,parent,folder:true})} ondragend={dragEnd}
      ondragover={event=>dragOver(event,path)} ondragleave={event=>{if(!event.currentTarget.contains(event.relatedTarget))destination=null;}}
      ondrop={event=>drop(event,path)}>
      <button type="button" class="folder" class:open title={name} aria-expanded={open} aria-disabled={searching||undefined}
        onclick={()=>{if(!searching)toggle(path);}}>
        <ChevronRight size={13} class="chevron"/><Folder size={14}/><span>{name}</span>
      </button>
      <button type="button" class="action" title={'New subfolder in '+name} aria-label={'New subfolder in '+name}
        onclick={()=>{if(!expanded.has(path))toggle(path);onNewFolder(path);}}><FolderPlus size={14}/></button>
    </div>
    {#if open}
      <div class="branch">
        {@render branch(child,path)}
      </div>
    {/if}
  {/each}
  {#each node.entries as entry (entry.id)}
    <div class="tree-row" role="group" draggable="true"
      ondragstart={event=>dragStart(event,{id:entry.id,parent:entry.folder,folder:false})} ondragend={dragEnd}>
      {@render children(entry.id)}
      <button type="button" class="action" title={'Move '+entry.name+' to folder'} aria-label={'Move '+entry.name+' to folder'}
        onclick={()=>onMove(entry)}><Ellipsis size={14}/></button>
    </div>
  {/each}
{/snippet}

<div class="tree">
  {#if dragging?.parent}
    <div role="group" class="root-drop" class:drop-target={destination===''}
      ondragover={event=>dragOver(event,'')} ondragleave={()=>destination=null} ondrop={event=>drop(event,'')}>
      Move to category root
    </div>
  {/if}
  {@render branch(tree,'')}
  {#if searching&&!tree.folders.size&&!tree.entries.length}<small>No matches</small>{/if}
</div>

<style>
  :global(body.studio #app) .tree-row .folder{display:flex;align-items:center;justify-content:flex-start;gap:.3rem;padding:.32rem .15rem;
    font-size:.79rem;flex:1;min-width:0;background:none;border-color:transparent;text-align:left}
  .folder :global(svg){flex:none}
  :global(body.studio #app) .folder :global(.chevron){width:13px;height:13px}
  .folder.open :global(.chevron){transform:rotate(90deg)}
  .branch{margin-left:.5rem;padding-left:.28rem;border-left:1px solid var(--line)}
  .tree-row{display:flex;align-items:stretch;min-width:0}
  .tree-row :global(.item){min-width:0}
  .folder span,.tree-row :global(.item span){overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
  .action{border-color:transparent;background:none;padding:.16rem .18rem;color:var(--muted)}
  .tree{position:relative}
  .root-drop{position:absolute;bottom:100%;left:0;right:0;z-index:1;background:var(--panel);
    border:1px dashed var(--line);padding:.28rem;font-size:.72rem;color:var(--muted)}
  .drop-target{background:var(--well);outline:1px solid var(--accent);outline-offset:-1px}
  @media(hover:hover){.action{opacity:0}.tree-row:hover .action,.tree-row:focus-within .action{opacity:1}}
</style>
