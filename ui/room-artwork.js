import {platformGravity,roomBorder} from '../src/schema.mjs';
  const collision = {
    static: '#ffc875', one_way: '#97d2f0', ladder: '#a8d4aa', fluid: '#78d3cc',
    dynamic: '#f7a270', kinematic: '#f7a270', breakable: '#f3a197', sensor: '#c8a6f0',
  };
export function drawRoomArtwork(ctx, frame, image) {
    const {view,width,height,size,scale,backgroundColor,backgroundUrl,previewOnly,collisionView,authoring,
      tileArt,spriteArt,spriteSizes,sprites,tiles,authoredVariants,previewModes}=frame;
    const hiddenLayers=new Set(frame.hiddenLayers);
    const background=image(backgroundUrl);
    const available=img=>img&&(img.naturalWidth??img.width)>0&&(img.complete??true);
    function tileVariant(id,x,y,selected){return selected??((x*37+y*17)%(authoredVariants[id]||1));}
    function spriteSize(actor){
      const compiled=spriteSizes[actor.sprite];if(compiled)return compiled;
      const definition=sprites[actor.sprite],img=image(spriteArt[actor.sprite]);
      return [definition?.width??((img?.naturalWidth??img?.width)||size),definition?.height??((img?.naturalHeight??img?.height)||size)];
    }
    function orderedLayers(map){return map.layers.map((item,index)=>({item,index,order:item.order??index})).sort((a,b)=>a.order-b.order||a.index-b.index);}

    ctx.imageSmoothingEnabled = false;
    ctx.fillStyle = backgroundColor ?? view.background ?? '#101a23';
    ctx.fillRect(0,0,width,height);
    if (available(background))ctx.drawImage(background,0,0,width,height);
    const topDown = (view.view ?? (Math.abs(view.gravity ?? platformGravity) < .01 ? 'top_down' : 'platformer')) === 'top_down';
    const entries = [
      ...orderedLayers(view).filter(({index})=>!hiddenLayers.has(index)).map(entry=>({...entry, sprite:false})),
      ...view.entities.map((actor,index)=>({actor,index,sprite:true,order:actor.layer ?? sprites[actor.sprite]?.layer ?? 0})),
    ].sort((a,b)=>a.order-b.order || Number(a.sprite)-Number(b.sprite)
      || ((view.ySort ?? topDown) && a.sprite && b.sprite
        ? (a.actor.y+spriteSize(a.actor)[1]/2)-(b.actor.y+spriteSize(b.actor)[1]/2) : a.index-b.index));
    for (const entry of entries) {
      if (entry.sprite) {
        const actor = entry.actor;
        const [w,h] = spriteSize(actor);
        const img = image(spriteArt[actor.sprite]);
        if (available(img)) {
          ctx.save();
          ctx.translate(Math.round(actor.x-w/2)+(actor.flipX?w:0),Math.round(actor.y-h/2));
          if (actor.flipX) ctx.scale(-1,1);
          ctx.drawImage(img,0,0,w,h);
          ctx.restore();
        }
        else { ctx.fillStyle = '#a16b8c'; ctx.fillRect(actor.x-w/2,actor.y-h/2,w,h); }
        continue;
      }
      for (const [x,y,id,variantIndex] of entry.item.cells) {
        const art = tileArt[id];
        const img = image(art?.[tileVariant(id,x,y,variantIndex)] ?? art?.[0]);
        if (available(img)) ctx.drawImage(img,x*size,y*size,size,size);
        else { ctx.fillStyle = '#736485'; ctx.fillRect(x*size,y*size,size,size); }
      }
    }

    if (previewOnly) return;
    if (collisionView) {
      const border = roomBorder(view,topDown);
      if (border !== 'open') {
        const inset = Math.max(1, 1.5 / scale);
        ctx.strokeStyle = collision.static;
        ctx.lineWidth = inset;
        if (border === 'closed') ctx.strokeRect(inset/2,inset/2,width-inset,height-inset);
        else { ctx.beginPath(); ctx.moveTo(inset/2,0); ctx.lineTo(inset/2,height); ctx.moveTo(width-inset/2,0); ctx.lineTo(width-inset/2,height); ctx.stroke(); }
        ctx.lineWidth = 1;
      }
      for (const {item,index} of orderedLayers(view)) {
        if (!(authoring?.collision?.[index]??item.collidable) || hiddenLayers.has(index)) continue;
        for (const [x,y,id,variantIndex] of item.cells) {
          const type = previewModes[id]?.[tileVariant(id,x,y,variantIndex)] ?? tiles[id]?.physics?.mode ?? 'static';
          const color = collision[type];
          if (!color) continue;
          ctx.fillStyle = color + '65';
          ctx.fillRect(x*size,y*size,size,size);
          ctx.strokeStyle = color;
          if (type === 'one_way') {
            ctx.beginPath();
            ctx.moveTo(x*size,y*size+1);
            ctx.lineTo((x+1)*size,y*size+1);
            ctx.stroke();
          } else ctx.strokeRect(x*size+.5,y*size+.5,size-1,size-1);
        }
      }
    }
  }

