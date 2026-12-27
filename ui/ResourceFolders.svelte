<script>
  import {Folder, Plus} from '@lucide/svelte';
  import NewFolderDialog from './NewFolderDialog.svelte';

  let {folders,folder=$bindable(''),onCreate}=$props();
  let creating=$state(false);
  const parent=$derived(folder.split('/').slice(0,-1).join('/'));
  const children=$derived(folders.filter(path=>path.split('/').slice(0,-1).join('/')===folder).toSorted());
  $effect(()=>{if(folder&&!folders.includes(folder))folder='';});
</script>

<nav class="row folder-bar" aria-label="Resource folders">
  <button type="button" aria-current={!folder?'location':undefined} onclick={()=>folder=''}>All resources</button>
  {#if folder}
    <button type="button" onclick={()=>folder=parent}>Up</button>
    <span aria-current="location">{folder}</span>
  {/if}
  {#each children as path (path)}
    <button type="button" onclick={()=>folder=path}><Folder size={14}/>{path.split('/').at(-1)}</button>
  {/each}
  <button type="button" onclick={()=>creating=true}><Plus size={14}/>New folder…</button>
</nav>
{#if creating}
  <NewFolderDialog parent={folder} onClose={()=>creating=false}
    onCreate={name=>{folder=onCreate(folder,name);creating=false;}}/>
{/if}

<style>
  .folder-bar{flex-wrap:wrap;min-width:0}
  [aria-current]{color:var(--accent);overflow-wrap:anywhere}
</style>
