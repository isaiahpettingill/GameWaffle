<script>
  import {untrack} from 'svelte';
  import Modal from './Modal.svelte';
  import {maxParameters,parameterSignature,parameterTypes,routineNameError} from '../src/script.mjs';
  let {definition,onApply,onClose,instanceEnabled=false}=$props();
  const receiver=['__gw_inventory','__gw_self'];
  let instance=$derived(parameters[0]?.name===receiver[0]&&parameters[1]?.name===receiver[1]);
  function toggleInstance(){
    if(instance)parameters=parameters.slice(2);
    else if(parameters.length<=maxParameters-2)parameters=[{name:receiver[0],type:'string',id:nextId++},{name:receiver[1],type:'integer',id:nextId++},...parameters];
    else error='An instance method needs two receiver parameters.';
  }
  let name=$state(untrack(()=>definition.name)),error=$state('');
  let nextId=0;
  let parameters=$state(untrack(()=>definition.parameters.map(param=>({...param,original:param.name,id:nextId++}))));
  function add(){
    let n=parameters.length+1;
    while(parameters.some(param=>param.name==='arg'+n))n++;
    parameters.push({name:'arg'+n,type:'integer',id:nextId++});
  }
  function submit(){
    const values=$state.snapshot(parameters);
    try{
      const reason=routineNameError(name);
      if(reason)throw Error(reason+'.');
      parameterSignature(values.map(({name,type})=>[name,type]));
      onApply(name,values);
    }catch(err){error=err.message;}
  }
</script>

<Modal title={definition.isFunction?'Edit Function':'Edit Procedure'} {onClose}>
  <form onsubmit={event=>{event.preventDefault();submit();}}>
    <label>Name<input bind:value={name}></label>
    {#if instanceEnabled}<label><input type="checkbox" checked={instance} onchange={toggleInstance}>Instance method (inventory and object index)</label>{/if}
    {#each parameters as parameter,index (parameter.id)}
      <div class="parameter">
        <label>{instance&&index<2?(index===0?'Inventory':'Object index'):'Parameter '+(index+1)}<input disabled={instance&&index<2} bind:value={parameter.name}></label>
        <label>Type<select disabled={instance&&index<2} bind:value={parameter.type}>
          {#each parameterTypes as value}<option {value}>{value[0].toUpperCase()+value.slice(1)}</option>{/each}
        </select></label>
        <button type="button" disabled={instance&&index<2} aria-label={'Remove parameter '+(index+1)}
          onclick={()=>parameters=parameters.filter(item=>item.id!==parameter.id)}>Remove</button>
      </div>
    {/each}
    {#if parameters.length<maxParameters}<button class="add" type="button" onclick={add}>Add parameter</button>{/if}
    {#if error}<p class="error" role="alert">{error}</p>{/if}
    <div class="dialog-actions"><button type="button" onclick={onClose}>Cancel</button><button class="primary">Apply</button></div>
  </form>
</Modal>
<style>
  .parameter{display:grid;grid-template-columns:minmax(0,1fr) minmax(0,.85fr) auto;gap:.45rem;align-items:end}
  label{display:grid;gap:.2rem;color:var(--muted);min-width:0}
  .add{justify-self:start}
</style>
