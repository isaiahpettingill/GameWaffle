<script>
  import {Plus,X} from '@lucide/svelte';
  import Modal from './Modal.svelte';
  import {resourceName} from '../src/resource-name.mjs';
  let {tables,sprites,onChange}=$props();
  let adding=$state(false),name=$state('');
  const add=()=>{
    const title=name.trim();
    const sprite=Object.keys(sprites)[0];
    if(!title||!sprite)return;
    const id=resourceName(title,'encounter',[tables]);
    onChange({...tables,[id]:{name:title,choices:[{sprite,weight:1}]}});
    adding=false;
  };
  const update=(id,table)=>onChange({...tables,[id]:table});
  function remove(id){
    const next={...tables};delete next[id];onChange(next,id);
  }
  const options=choices=>[null,...Object.keys(sprites)].filter(sprite=>!choices.some(choice=>choice.sprite===sprite));
</script>

<section aria-label="Encounter tables">
  <div class="row heading"><h3>Encounter tables</h3><button type="button" disabled={!Object.keys(sprites).length}
    onclick={()=>{name='';adding=true;}}><Plus size={14}/>New table…</button></div>
  <p class="muted">Choose weighted outcomes once, then assign the table to any placed entity.</p>
  {#each Object.entries(tables) as [id,table] (id)}
    <div class="table">
      <div class="row heading">
        <label class="stack">Table name <input value={table.name} maxlength="100" onchange={event=>{
          const name=event.currentTarget.value.trim();if(name)update(id,{...table,name});
        }}></label>
        <button class="icon-button small-button" aria-label={'Remove table '+table.name} onclick={()=>remove(id)}><X size={16}/></button>
      </div>
      {#each table.choices as choice,index}
        <div class="outcome">
          <label class="stack">Outcome <select value={choice.sprite??''} onchange={event=>update(id,{...table,choices:table.choices.map((entry,i)=>
            i===index?{...entry,sprite:event.currentTarget.value||null}:entry)})}>
            {#each [choice.sprite,...options(table.choices)] as sprite}<option value={sprite??''}>{sprites[sprite]?.title??sprite??'Empty'}</option>{/each}
          </select></label>
          <label class="stack">Weight <input type="number" min="1" max="100" value={choice.weight} onchange={event=>{
            const weight=event.currentTarget.valueAsNumber;
            if(!Number.isInteger(weight)||weight<1||weight>100){event.currentTarget.value=String(choice.weight);return;}
            update(id,{...table,choices:table.choices.map((entry,i)=>i===index?{...entry,weight}:entry)});
          }}></label>
          <button class="small-button icon-button" aria-label={'Remove outcome '+(sprites[choice.sprite]?.title??choice.sprite??'Empty')}
            disabled={table.choices.length===1} onclick={()=>update(id,{...table,choices:table.choices.filter((_,i)=>index!==i)})}><X size={14}/></button>
        </div>
      {/each}
      <button class="small-button" disabled={table.choices.length>=16||!options(table.choices).length}
        onclick={()=>update(id,{...table,choices:[...table.choices,{sprite:options(table.choices)[0],weight:1}]})}><Plus size={14}/>Add outcome</button>
    </div>
  {/each}
</section>
{#if adding}
  <Modal title="New Encounter Table" onClose={()=>adding=false}>
    <form onsubmit={event=>{event.preventDefault();add();}}>
      <label class="stack">Table name<input bind:value={name} maxlength="100" required></label>
      <div class="row modal-actions"><button type="button" onclick={()=>adding=false}>Cancel</button><button class="primary" disabled={!name.trim()}>Create table</button></div>
    </form>
  </Modal>
{/if}

<style>
  section{display:grid;gap:.6rem}h3,p{margin:0} .heading{align-items:end;justify-content:space-between;gap:.5rem}
  .table{display:grid;gap:.35rem;border:1px solid var(--line,#3c3b56);border-radius:5px;padding:.5rem;min-width:0;max-width:40rem}
  .table button{justify-self:start}.stack{display:grid;gap:.25rem;min-width:0}.heading label{flex:1}
  .outcome{display:grid;grid-template-columns:minmax(0,1fr) minmax(3.6rem,5rem) auto;gap:.4rem;align-items:end}
  select,input{width:100%;min-width:0}.modal-actions{justify-content:end;margin-top:.75rem}
</style>
