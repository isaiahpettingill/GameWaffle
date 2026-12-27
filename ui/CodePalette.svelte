<script>
  import {groups} from './block-groups.js';
  import {paletteRows,categoryColor,snippetDragType,statementDragType} from './code-palette.js';
  let {scope,onInsert,onResource,disabled=false}=$props();
  let query=$state('');
  const search=$derived(query.trim().toLowerCase());
  const categories=$derived.by(()=>{
    const buckets=new Map();
    for(const row of paletteRows(scope)){
      if(search&&![row.name,row.id,row.label,groups[row.group]?.name].some(value=>value?.toLowerCase().includes(search)))continue;
      if(!buckets.has(row.group))buckets.set(row.group,[]);
      buckets.get(row.group).push(row);
    }
    return Object.keys(groups).filter(key=>buckets.has(key)).map(key=>({key,...groups[key],rows:buckets.get(key)}));
  });
  function drag(event,row){
    if(!event.dataTransfer)return;
    event.dataTransfer.setData(snippetDragType,JSON.stringify({code:row.code,statement:row.statement}));
    if(row.statement)event.dataTransfer.setData(statementDragType,'1');
    event.dataTransfer.setData('text/plain',row.code);
    event.dataTransfer.effectAllowed='copy';
  }
</script>

<aside aria-label="Script functions" class="code-palette">
  <div class="palette-tools">
    <input aria-label="Find functions" placeholder="Find functions" type="search" bind:value={query} {disabled}>
    {#if onResource}<button type="button" {disabled} onclick={onResource}>Text resource…</button>{/if}
  </div>
  <div class="categories">
    {#each categories as category (category.key)}
      <details open={Boolean(search)||category.key==='motion'} style:--code-color={categoryColor(category.key)}>
        <summary>{category.name}</summary>
        {#each category.rows as row (row.id)}
          <button type="button" draggable={!disabled} {disabled} onclick={()=>onInsert(row)} ondragstart={event=>drag(event,row)} title={row.code}>
            <span>{row.label}</span><code>{row.name}</code>
          </button>
        {/each}
      </details>
    {/each}
    {#if search&&!categories.length}<p role="status">No matching functions.</p>{/if}
  </div>
</aside>

<style>
  .code-palette{display:flex;flex-direction:column;min-height:0;min-width:0;background:#181825;border-right:1px solid var(--line)}
  .palette-tools{display:grid;gap:.3rem;padding:.4rem;border-bottom:1px solid var(--line)}
  .palette-tools input{min-width:0;width:100%}
  .categories{overflow:auto;padding:.3rem}
  summary{cursor:pointer;padding:.28rem;color:var(--code-color);font-weight:600}
  details button{display:grid;gap:.12rem;overflow:hidden;width:100%;height:auto;text-align:left;padding:.28rem .45rem;border:1px solid transparent;background:none;cursor:grab}
  details button:hover{border-color:var(--line);background:#252536}
  details button code{color:var(--code-color);overflow:hidden;text-overflow:ellipsis;font-size:.78rem}
  details button span{overflow-wrap:anywhere;color:var(--muted);font-size:.75rem}
  p{margin:.45rem;color:var(--muted)}
</style>