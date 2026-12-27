<script>
  import {Search} from '@lucide/svelte';
  import Modal from './Modal.svelte';
  import ResourceFolders from './ResourceFolders.svelte';
  import PagedList from './PagedList.svelte';

  let {entries,selected,folders,placements,onChoose,onAdd,onEdit,onCreateFolder,onClose}=$props();
  let query=$state(''),folder=$state(''),results;
  const resources=$derived(Object.keys(entries).sort().filter(key=>!folder||placements[key]===folder));
  const normalize=text=>text.replace(/[\s_]+/g,' ').trim().toLowerCase();
  const matches=(value,query)=>normalize(query).split(' ').every(word=>normalize(value).includes(word));
  function searchKeys(event){
    if(event.key!=='Enter')return;
    const item=results?.querySelector('[data-resource]');
    if(item){event.preventDefault();item.click();}
  }
</script>

<Modal title="Choose resource" width="52rem" {onClose}>
  <div class="picker">
    <label class="search"><Search size={16} aria-hidden="true"/><input type="search" aria-label="Search resources"
      placeholder="Search resources…" bind:value={query} onkeydown={searchKeys}></label>
    <ResourceFolders {folders} bind:folder onCreate={onCreateFolder}/>
    <div class="results" bind:this={results}>
      {#key folder}
        <PagedList items={resources} label="resources" size={10} {query} matchesQuery={matches} text={key=>`${key} ${entries[key]}`}>
          {#snippet children(key)}
            <button type="button" class="resource" data-resource aria-label={key} aria-pressed={key===selected} title={key} onclick={()=>onChoose(key)}>
              <span>{key}</span><small>{entries[key].trim().replace(/\s+/g,' ')}</small>
            </button>
          {/snippet}
        </PagedList>
        {#if !query.trim()&&!resources.length}<small>No resources</small>{/if}
      {/key}
    </div>
    <div class="dialog-actions">
      <button type="button" onclick={onClose}>Cancel</button>
      {#if Object.hasOwn(entries,selected)}<button type="button" onclick={()=>onEdit(selected)}>Edit resource…</button>{/if}
      <button type="button" class="primary" onclick={()=>onAdd(query.trim(),folder)}>+ Add resource…</button>
    </div>
  </div>
</Modal>

<style>
  .picker{display:grid;gap:.7rem;min-width:0}
  .search{display:flex;align-items:center;gap:.55rem;color:var(--muted)}
  .search input{width:100%;min-width:0}
  .results{display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:.4rem}
  .results>small,.results :global(.pager){grid-column:1/-1}
  .resource{display:grid;justify-content:stretch;min-width:0;min-height:3rem;padding:.45rem .65rem;text-align:left;gap:.18rem}
  .resource>*{overflow:hidden;white-space:nowrap;text-overflow:ellipsis}
  .resource>small{color:var(--muted);font-weight:400}
  .resource[aria-pressed=true]{border-color:var(--accent)}
  @media(max-width:36rem){.results{grid-template-columns:minmax(0,1fr)}}
</style>
