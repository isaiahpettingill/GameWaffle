<script>
  import {untrack} from 'svelte';
  import Modal from './Modal.svelte';
  import Sections from './Sections.svelte';
  import {tileOutline} from '../src/colliders.mjs';
  import {resolveTileTag} from '../src/tile-tag.mjs';
  let {entity,art,tile=false,onApply,onClose}=$props();
  const tools={Rectangle:'rectangle',Circle:'circle',Pill:'pill'};
  let frameIndex=$state(0),tool=$state('Rectangle'),shapes=$state(untrack(()=>({...entity.frameColliders})));
  let colliderMode=$state(untrack(()=>entity.collider??'silhouette'));
  let surface=$state(), drag=$state.raw(null),pending=$state.raw(null),outline=$state('');
  const width=$derived(art.width),height=$derived(art.height);
  const indices=$derived((tile&&art.tagFrames?.[resolveTileTag(art.tags??[],entity.tag)]) || Array.from({length:art.frames??1},(_,index)=>index));
  const frames=$derived([...new Set(indices)]);
  const frame=$derived(frames[frameIndex]??frames[0]);
  const placed=$derived(shapes[frame]??[]);
  const url=$derived('./api/room-art?path='+encodeURIComponent(entity.source)+'&frame='+frame+'&revision='+art.revision);
  $effect(()=>{
    if(!tile)return;
    const source=url,w=width,h=height;
    if(entity.collider==='box'){outline=`M0 0H${w}V${h}H0Z`;return;}
    const image=new Image();
    let active=true;
    outline='';
    image.src=source;
    image.decode().then(()=>{
      if(!active)return;
      const canvas=document.createElement('canvas');
      canvas.width=w;canvas.height=h;
      const ctx=canvas.getContext('2d');
      ctx.drawImage(image,0,0);
      outline=tileOutline(ctx.getImageData(0,0,w,h).data,w,h);
    }).catch(()=>{});
    return ()=>{active=false;};
  });

  function point(event){
    const box=surface.getBoundingClientRect();
    return {
      x:Math.round(Math.max(0,Math.min(width,(event.clientX-box.left)*width/box.width))),
      y:Math.round(Math.max(0,Math.min(height,(event.clientY-box.top)*height/box.height))),
    };
  }
  function start(event){
    if(event.button!==0||placed.length>=8)return;
    drag={...point(event),id:event.pointerId};
    surface.setPointerCapture(event.pointerId);
  }
  function move(event){
    if(drag?.id!==event.pointerId)return;
    const to=point(event);
    const w=Math.abs(to.x-drag.x),h=Math.abs(to.y-drag.y),side=Math.min(w,h);
    const horizontal=tool==='Circle'?side:w,vertical=tool==='Circle'?side:h;
    pending={kind:tools[tool],x:to.x<drag.x?drag.x-horizontal:drag.x,y:to.y<drag.y?drag.y-vertical:drag.y,w:horizontal,h:vertical};
  }
  function finish(event,apply){
    if(drag?.id!==event.pointerId)return;
    if(apply)move(event);
    if(apply&&pending?.w>=1&&pending.h>=1)shapes[frame]=[...placed,pending];
    drag=null;pending=null;
  }
  function apply(){
    const authored=Object.fromEntries(Object.entries($state.snapshot(shapes)).filter(([,shapes])=>shapes.length));
    onApply(Object.keys(authored).length?authored:undefined,colliderMode==='silhouette'?undefined:colliderMode);
  }
</script>

<Modal title={tile?'Tile colliders':'Frame Colliders'} {onClose}>
  <div class="row toolbar">
    {#if !tile}<label>Default collider<select bind:value={colliderMode}>
      <option value="silhouette">Animated silhouette</option>
      <option value="fixed_silhouette">Fixed silhouette</option>
      <option value="box">Box</option>
    </select></label>{/if}
    {#if frames.length>1}<label>Frame<select bind:value={frameIndex}>{#each frames as source,index}
      <option value={index}>Frame {source+1}{shapes[source]?.length?' · custom':''}</option>
    {/each}</select></label>{/if}
    <Sections labels={Object.keys(tools)} bind:value={tool}/>
  </div>
  <svg class="drawing" role="application" aria-label="Collider drawing canvas" viewBox={`0 0 ${width} ${height}`}
    style:aspect-ratio={width+'/'+height} style:--frame-width={(44*width/height)+'dvh'} bind:this={surface}
    onpointerdown={start} onpointermove={move} onpointerup={event=>finish(event,true)} onpointercancel={event=>finish(event,false)}
    onlostpointercapture={event=>finish(event,false)}>
    <image href={url} x="0" y="0" {width} {height}/>
    {#if tile&&!placed.length&&!pending&&outline}<path class="outline" d={outline}/>{/if}
    {#each [...placed,...(pending?[pending]:[])] as shape}
      {#if shape.kind==='circle'}
        <circle cx={shape.x+shape.w/2} cy={shape.y+shape.h/2} r={shape.w/2}/>
      {:else}
        <rect x={shape.x} y={shape.y} width={shape.w} height={shape.h} rx={shape.kind==='pill'?Math.min(shape.w,shape.h)/2:0}/>
      {/if}
    {/each}
  </svg>
  <div class="row shape-tools">
    <small>{placed.length?placed.length+' of 8 shapes':'Using the default collider'}</small>
    <button disabled={!placed.length} onclick={()=>shapes[frame]=placed.slice(0,-1)}>Undo shape</button>
    <button disabled={!placed.length} onclick={()=>shapes[frame]=[]}>Clear frame</button>
  </div>
  <div class="dialog-actions"><button onclick={onClose}>Cancel</button><button class="primary" onclick={apply}>Apply colliders</button></div>
</Modal>
<style>
  .toolbar{align-items:end;margin-bottom:.45rem}
  .toolbar :global(.sections){margin:0}
  label{display:grid;gap:.24rem;color:var(--muted)}
  .drawing{display:block;width:min(100%,22rem,var(--frame-width));max-height:44dvh;margin:auto;touch-action:none;cursor:crosshair;
    background:repeating-conic-gradient(#313244 0% 25%,#242434 0% 50%) 0 / 1.3rem 1.3rem}
  image{image-rendering:pixelated;pointer-events:none}
  :is(rect,circle,.outline){fill:#89dceb32;stroke:#89dceb;vector-effect:non-scaling-stroke;stroke-width:1.5px;pointer-events:none}
  .outline{fill:none;stroke-linecap:square}
  .shape-tools{margin-top:.45rem}
  .shape-tools small{margin-right:auto}
</style>
