<script>
  import {ChevronRight,Folder,FolderPlus,Ellipsis} from '@lucide/svelte';
  let {entries,folders,query,onMove,onNewFolder,children}=$props();
  let expanded=$state(new Set());
  const searching=$derived(Boolean(query.trim()));
  function toggle(path){
    const next=new Set(expanded);
    if(next.has(path))next.delete(path);else next.add(path);
    expanded=next;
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
    <div class="tree-row">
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
    <div class="tree-row">
      {@render children(entry.id)}
      <button type="button" class="action" title={'Move '+entry.name+' to folder'} aria-label={'Move '+entry.name+' to folder'}
        onclick={()=>onMove(entry)}><Ellipsis size={14}/></button>
    </div>
  {/each}
{/snippet}

{@render branch(tree,'')}
{#if searching&&!tree.folders.size&&!tree.entries.length}<small>No matches</small>{/if}

<style>
  .folder{display:flex;align-items:center;gap:.3rem;padding:.32rem .15rem;font-size:.79rem;
    flex:1;min-width:0;background:none;border-color:transparent;text-align:left}
  .folder :global(svg){flex:none}
  .folder.open :global(.chevron){transform:rotate(90deg)}
  .branch{margin-left:.5rem;padding-left:.28rem;border-left:1px solid var(--line)}
  .tree-row{display:flex;align-items:stretch;min-width:0}
  .tree-row :global(.item){min-width:0}
  .folder span,.tree-row :global(.item span){overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
  .action{border-color:transparent;background:none;padding:.16rem .18rem;color:var(--muted)}
  @media(hover:hover){.action{opacity:0}.tree-row:hover .action,.tree-row:focus-within .action{opacity:1}}
</style>
