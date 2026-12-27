<script>
  import {Database, Pencil, Plus, Search} from '@lucide/svelte';
  import ResourceFolders from './ResourceFolders.svelte';
  import SearchSelect from './SearchSelect.svelte';
  import {resourceTables,validResourceText,resourceLanguageCode,resourceLanguageName as nameOf} from '../src/resource-tables.mjs';

  let {value, resources={}, folders=[], placements={}, onCreateFolder, onEdit, onChange, onAdd, onGameScript}=$props();
  let language=$state(''), query=$state(''), error=$state(''), folder=$state('');
  const effective=$derived(resourceTables(value,resources));
  const defaultLanguage=$derived(effective.locale);
  const base=$derived(effective.tables[defaultLanguage]??{});
  const locale=$derived(Object.hasOwn(effective.tables,language)?language:defaultLanguage);
  const edited=$derived(value?.tables?.[locale]??{});
  const translating=$derived(locale!==defaultLanguage);
  const search=$derived(query.trim().toLowerCase());
  const rows=$derived(Object.keys(base).sort().filter(key=>(!folder||placements[key]===folder)&&(!search||[key,base[key],edited[key]??''].some(
    text=>text.toLowerCase().includes(search)))));

  const languageNames=new Intl.DisplayNames(['en'],{type:'language',fallback:'none'});
  const alphabet='abcdefghijklmnopqrstuvwxyz';
  const lineRows=text=>Math.min(7,(text.match(/\n/g)?.length??0)+1);
  const languageChoices=[...Array.from(alphabet,a=>Array.from(alphabet,b=>a+b)).flat(),
    'en-us','en-gb','es-419','pt-br','pt-pt','zh-hans','zh-hant','fr-ca']
    .map(value=>({value,label:languageNames.of(value)})).filter(entry=>entry.label)
    .sort((a,b)=>a.label.localeCompare(b.label));
  const available=$derived(languageChoices.filter(entry=>!Object.hasOwn(effective.tables,entry.value)));
  const languages=$derived(Object.keys(effective.tables).map(id=>({value:id,label:nameOf(id)})));

  function write(id,table,newDefault=defaultLanguage||id){
    const tables={...value?.tables,[id]:table};
    tables[newDefault]??={};
    onChange({locale:newDefault,tables});
    error='';
  }
  function addLanguage(id){
    if(!id||Object.hasOwn(effective.tables,id))return;
    write(id,{});
    language=id;
  }
  function customLanguage(query){
    const id=resourceLanguageCode(query);
    if(!id||Object.keys(effective.tables).some(key=>key.toLowerCase()===id)
      ||languageChoices.some(option=>option.value!==id&&option.label.toLowerCase()===query.trim().toLowerCase()))return null;
    const name=nameOf(id);
    return {value:id,label:name===id?`Add “${id}”`:`Add ${name} (${id})`};
  }
  function setDefault(){
    const previous=Object.fromEntries(Object.entries(value?.tables?.[defaultLanguage]??{})
      .filter(([key])=>!Object.hasOwn(resources,key)));
    write(locale,{...previous,...edited},locale);
  }
  function translate(id,text){
    if(!validResourceText(text)){error='Use up to 4096 bytes per text resource.';return;}
    write(locale,{...edited,[id]:text});
  }
  function resetTranslation(id){
    const table={...edited};
    delete table[id];
    write(locale,table);
  }
</script>

<section class="resources card" aria-labelledby="resources-title">
  <header class="heading row">
    <h2 id="resources-title">Resources</h2>
    <div class="row">
      {#if Object.keys(resources).length}<button type="button" onclick={onGameScript}>Game script</button>{/if}
      <button type="button" class="primary" onclick={()=>onAdd(()=>{language='';query='';error='';},folder)}><Plus size={15}/>Add text…</button>
    </div>
  </header>
  <div class="tools">
    <label class="search"><Search size={15} aria-hidden="true"/><input type="search" aria-label="Find a resource" placeholder="Find a resource…" bind:value={query}></label>
    {#if languages.length}
      <label class="stack">Language
        <select aria-label="Resource language" value={locale} onchange={event=>{language=event.currentTarget.value;error='';}}>
          {#each languages as entry}<option value={entry.value}>{entry.label}{entry.value===defaultLanguage?' (default)':''}</option>{/each}
        </select>
      </label>
    {/if}
    <SearchSelect label="Add language" value="" options={available} placeholder="Choose a language…"
      searchPlaceholder="Search or enter a language code…" customOption={customLanguage} onChange={addLanguage}/>
    {#if translating}<button type="button" onclick={setDefault}>Use as default</button>{/if}
  </div>
  <ResourceFolders {folders} bind:folder onCreate={onCreateFolder}/>
  {#if error}<p role="alert" class="error">{error}</p>{/if}
  {#if rows.length}
    <table role="table">
      <thead><tr><th scope="col">Key</th><th scope="col">{nameOf(defaultLanguage)}</th>
        {#if translating}<th scope="col">{nameOf(locale)}</th>{/if}</tr></thead>
      <tbody role="rowgroup">{#each rows as id (id)}
        {@const defined=Object.hasOwn(resources,id)}
        <tr role="row">
          <th scope="row" role="rowheader"><code>{#each id.split(/(?<=_)/) as part}{part}<wbr>{/each}</code>
            <button type="button" class="icon-button resource-edit" aria-label={'Edit '+id} title={'Edit '+id} onclick={()=>onEdit(id)}><Pencil size={13}/></button>
            {#if defined}<small>Game script</small>{/if}
          </th>
          <td role="cell">
            <span class="cell-language" aria-hidden="true">{nameOf(defaultLanguage)}</span>
            {#if translating||defined&&!Object.hasOwn(edited,id)}<span class="base-value">{base[id]}</span>
            {:else}
              <textarea rows={lineRows(base[id])} aria-label={id} maxlength="4096" value={base[id]} onchange={event=>translate(id,event.currentTarget.value)}></textarea>
              {#if defined}<button type="button" aria-label={'Use script text for '+id} onclick={()=>resetTranslation(id)}>Use script text</button>{/if}
            {/if}
          </td>
          {#if translating}<td class="translated" role="cell">
            <span class="cell-language" aria-hidden="true">{nameOf(locale)}</span>
            <textarea rows={lineRows(edited[id]??base[id])} aria-label={id} maxlength="4096" value={edited[id]??''} placeholder={base[id]}
              onchange={event=>translate(id,event.currentTarget.value)}></textarea>
            {#if Object.hasOwn(edited,id)}<button type="button" aria-label={'Use default for '+id} onclick={()=>resetTranslation(id)}>Use default</button>{/if}
          </td>{/if}
        </tr>
      {/each}</tbody>
    </table>
  {:else}
    <div class="empty">
      <Database size={22} aria-hidden="true"/>
      <strong>{query.trim()?'No matching resources':'No text resources yet'}</strong>
    </div>
  {/if}
</section>

<style>
  .resources{display:grid;gap:.75rem;padding:.75rem;min-width:0;container-type:inline-size}
  h2{margin:0;font-size:1rem}
  .heading,.heading>.row{flex-wrap:wrap}
  .tools{display:flex;flex-wrap:wrap;align-items:end;gap:.5rem}
  .tools :global(.search-select),.tools .stack{flex:0 1 13rem;min-width:min(8rem,100%)}
  .search{display:flex;align-items:center;gap:.4rem;min-width:min(12rem,100%);flex:1;color:var(--muted)}
  .search input{flex:1;min-width:0}
  table{width:100%;table-layout:fixed;border-collapse:collapse;font-size:.82rem}
  th,td{border-bottom:1px solid var(--line);padding:.48rem;text-align:left;vertical-align:top;overflow-wrap:anywhere}
  thead th:first-child{width:clamp(9rem,24cqi,17rem)}
  .resource-edit{display:inline-flex;margin-inline-start:.35rem;vertical-align:middle}
  th small{display:block;margin-top:.18rem;color:var(--muted);font-weight:400}
  thead{background:var(--well);color:var(--muted)}
  textarea{display:block;width:100%;min-width:0;min-height:2rem;max-height:18rem;line-height:1.45;resize:vertical;field-sizing:content}
  .translated button{margin-top:.22rem;min-height:1.55rem}
  .base-value{white-space:pre-wrap}
  .cell-language{display:none}
  .empty{display:grid;justify-items:center;gap:.45rem;padding:2rem .6rem;color:var(--muted);text-align:center}
  .empty :global(svg){color:var(--accent)}
  @container(max-width:35rem){
    .tools :global(.search-select),.tools .stack{flex:1 1 8rem}
    .search{flex-basis:100%}
    table,tbody,tr,tbody th,td{display:block}
    thead{position:absolute;inline-size:1px;block-size:1px;overflow:hidden;clip-path:inset(50%)}
    tbody tr{border-top:1px solid var(--line);padding:.6rem 0}
    tbody th,td{border:0;padding:.2rem 0}
    .cell-language{display:block;margin:.2rem 0;color:var(--muted)}
  }
</style>
