<script>
  import Modal from './Modal.svelte';
  let {parent='',onCreate,onClose}=$props();
  let name=$state(''), error=$state('');
  function submit(event){
    event.preventDefault();
    try{onCreate(name);}
    catch(err){error=err.message;}
  }
</script>

<Modal title="New folder" {onClose}>
  <form onsubmit={submit}>
    {#if parent}<small>In {parent}</small>{/if}
    <label>Folder name<input bind:value={name} required maxlength="80"></label>
    {#if error}<p class="error" role="alert">{error}</p>{/if}
    <div class="dialog-actions">
      <button type="button" onclick={onClose}>Cancel</button>
      <button class="primary" disabled={!name.trim()}>Create folder</button>
    </div>
  </form>
</Modal>
