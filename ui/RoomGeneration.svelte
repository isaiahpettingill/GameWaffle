<script>
  import {Plus,X,ArrowUp,ArrowDown} from '@lucide/svelte';
  import {roomStyles,starterRoom} from '../src/room-styles.mjs';
  import SearchSelect from './SearchSelect.svelte';
  let {room,roomId,rooms,roomAuthoring,view,size,onChange,onScript}=$props();
  const fromScript=$derived(roomAuthoring[roomId]?.generation);
  const config=$derived(fromScript??room.generation);
  const templates=$derived(config?.templates??[]);
  const canScrollX=$derived(room.cols*size>=256),canScrollY=$derived(room.rows*size>=256);
  const columns=$derived(config?.columns??3),rows=$derived(config?.rows??3);
  const styleOptions=$derived([...roomStyles.filter(([kind])=>kind==='scroll'||kind==='roguelike'&&view==='top_down'),['','Fixed room']]);
  const options=$derived(Object.entries(rooms).filter(([id,candidate])=>!templates.some(template=>template.room===id)
    && (id===roomId?config?.kind==='roguelike':!candidate.generation&&!roomAuthoring[id]?.generation)
    && (config?.kind==='roguelike'?(roomAuthoring[id]?.view??candidate.view)==='top_down':
      (roomAuthoring[id]?.view??candidate.view)===view&&candidate.cols===room.cols&&candidate.rows===room.rows))
    .map(([value,candidate])=>({value,label:candidate.title??value})));
  let pending=$state('');
  const change=(key,value)=>onChange({...config,[key]:value});
  const setStyle=kind=>{
    pending='';
    const value=kind?starterRoom(kind,size).generation:undefined;
    if(kind==='scroll'&&!canScrollX)value.direction='up';
    onChange(value);
  };
  const replace=(index,template)=>change('templates',templates.map((entry,i)=>i===index?template:entry));
  const number=(handler,event,limit)=>{
    const value=event.currentTarget.valueAsNumber;
    if(Number.isInteger(value)&&value>=1&&value<=limit)handler(value);
    else event.currentTarget.value=event.currentTarget.defaultValue;
  };
  function move(index,offset){
    const ordered=[...templates];
    [ordered[index],ordered[index+offset]]=[ordered[index+offset],ordered[index]];
    change('templates',ordered);
  }
  function toggleAngle(template,index,angle,checked){
    const enabled=template.rotations??[0];
    const next=checked?[...enabled,angle].sort((a,b)=>a-b):enabled.filter(value=>value!==angle);
    if(next.length)replace(index,{...template,rotations:next});
  }
</script>

<section aria-label="Room generation">
  <h3>Room generation</h3>
  {#if fromScript}<button class="small-button" onclick={onScript}>Edit room generation script</button>{/if}
  <fieldset class="generation-fields" disabled={Boolean(fromScript)}>
  <label class="stack">Style
    <select aria-label="Room style" value={config?.kind??''} onchange={event=>setStyle(event.currentTarget.value)}>
      {#each styleOptions.toReversed() as [value,label]}
        <option {value} disabled={value==='scroll'&&!canScrollX&&!canScrollY}>{label}</option>
      {/each}
    </select>
  </label>
  {#if !canScrollX&&!canScrollY}<p class="muted">For infinite scroll, make the room at least 256 px wide or tall.</p>{/if}
  {#if config?.kind==='roguelike'}
    <p class="muted">The generator joins clear openings in the collision map, including rotated rooms. Leave at least one tile of air at each edge you want to connect.</p>
    {#if roomAuthoring[roomId]?.portals}
      <p class="muted" aria-label="Detected openings">
        {#each ['left','right','top','bottom'] as side,index}
          {#if index>0} · {/if}{side}: {roomAuthoring[roomId].portals[index].length}
        {/each}
      </p>
    {/if}
    <div class="pair">
      <label class="stack">Dungeon columns <input type="number" min="1" max={Math.min(12,Math.floor(96/rows))} value={columns}
        onchange={event=>number(value=>change('columns',value),event,Math.min(12,Math.floor(96/rows)))}></label>
      <label class="stack">Dungeon rows <input type="number" min="1" max={Math.min(12,Math.floor(96/columns))} value={rows}
        onchange={event=>number(value=>change('rows',value),event,Math.min(12,Math.floor(96/columns)))}></label>
    </div>
    <label class="branch"><input type="checkbox" checked={config.branches!==false} onchange={event=>change('branches',event.currentTarget.checked)}> Vary the connections between rooms</label>
  {:else if config?.kind==='scroll'}
    <p class="muted">The camera scrolls through this room and its sections, then loops. Place player starts near the trailing edge.</p>
    <div class="pair">
      <label class="stack">Direction <select value={config.direction??'right'} onchange={event=>change('direction',event.currentTarget.value)}>
        {#each [['right','Right',canScrollX],['left','Left',canScrollX],['up','Up',canScrollY],['down','Down',canScrollY]] as [value,label,available]}
          <option {value} disabled={!available}>{label}</option>
        {/each}
      </select></label>
      <label class="stack">Speed (px/s) <input type="number" min="1" max="600" value={config.speed??36} onchange={event=>number(value=>change('speed',value),event,600)}></label>
    </div>
    <p class="muted">Sections need the same size and view. Make the scrolling axis at least 256 px long.</p>
  {/if}
  {#if config}
    <h4>{config.kind==='scroll'?'Course sections':'Room templates'}</h4>
    {#if !templates.length}<p class="muted">Uses this room until you add a template.</p>{/if}
    {#each templates as template,index (template.room)}
      <div class="template">
        <div class="row">
          <strong>{rooms[template.room]?.title??template.room}</strong>
          {#if config.kind==='scroll'}
            <button class="small-button icon-button" aria-label={'Move '+template.room+' up'} disabled={index===0} onclick={()=>move(index,-1)}><ArrowUp size={14}/></button>
            <button class="small-button icon-button" aria-label={'Move '+template.room+' down'} disabled={index===templates.length-1} onclick={()=>move(index,1)}><ArrowDown size={14}/></button>
          {/if}
          <button class="small-button icon-button" aria-label={'Remove template '+template.room}
            onclick={()=>change('templates',templates.filter(entry=>entry.room!==template.room))}><X size={14}/></button>
        </div>
        {#if config.kind==='roguelike'}
          <label class="stack weight">Weight <input type="number" min="1" max="100" value={template.weight??1}
            onchange={event=>number(value=>replace(index,{...template,weight:value}),event,100)}></label>
          <fieldset><legend>Allowed rotations</legend>
            {#each [0,90,180,270] as angle}
              {@const active=(template.rotations??[0]).includes(angle)}
              <label><input type="checkbox" checked={active} disabled={active&&(template.rotations??[0]).length===1}
                onchange={event=>toggleAngle(template,index,angle,event.currentTarget.checked)}> {angle}°</label>
            {/each}
          </fieldset>
        {/if}
      </div>
    {/each}
    {#if templates.length<16&&options.length}
      <div class="add">
        <SearchSelect label={config.kind==='scroll'?'Add course section':'Add room template'} value={pending} {options} onChange={value=>pending=value}/>
        <button class="small-button" disabled={!pending} onclick={()=>{change('templates',[...templates,{room:pending}]);pending='';}}><Plus size={14}/>Add</button>
      </div>
    {/if}
  {/if}
  </fieldset>
</section>

<style>
  section{display:grid;gap:.5rem;margin:.75rem 0;padding-top:.75rem;border-top:1px solid var(--line,#3c3b56);min-width:0}
  .generation-fields{display:grid;gap:.5rem;min-width:0;margin:0;padding:0}
  h3,h4,p{margin:0} .stack{display:grid;gap:.3rem;min-width:0}
  .pair{display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:.5rem}
  input[type=number],select{width:100%;min-width:0}
  .branch{display:flex;align-items:center;gap:.4rem}
  .template{padding:.45rem;border:1px solid var(--line,#3c3b56);border-radius:5px;min-width:0}
  .template .row{gap:.3rem;align-items:center;margin-bottom:.15rem}strong{min-width:0;overflow-wrap:anywhere;flex:1}
  .weight{max-width:6rem;margin:.3rem 0}fieldset{display:flex;flex-wrap:wrap;gap:.3rem .5rem;padding:.35rem;margin:0;border:0}
  fieldset label{white-space:nowrap;display:flex;align-items:center;gap:.25rem}
  .add{display:grid;grid-template-columns:minmax(0,1fr) auto;align-items:end;gap:.4rem}
</style>
