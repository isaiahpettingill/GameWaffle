import {drawWeather} from './room-weather.js';
import {shaderMaskLayers} from '../src/room-shaders.mjs';
import {postprocess} from './room-postprocess.js';
import {runShaderPipeline} from './shader-pipeline.js';
import {dialogue_lines,display_cells_frame,display_color,display_colors,hd_frame,room_gradient_region} from '../web-built/runtime/runtime.js';
import {cameraView,fitFrame} from './camera.js';
import {gamePixelSize,paintPixels,positionPixels} from './pixel-display.js';
const images = new WeakMap();
const rippleBuffers = new WeakMap();
const sceneBuffers = new WeakMap();
const frameBuffers = new WeakMap();
const logicalDisplays = new WeakMap();
const cellBuffers = new WeakMap();
const cellSize=8,displayCellsAbi=39;
const gradients = new WeakMap();
const glyphTints = new WeakMap();

function tintedGlyph(image, x, y, width, height, color) {
  if(!glyphTints.has(image))glyphTints.set(image,new Map());
  const glyphs=glyphTints.get(image),id=[x,y,width,height,...color].join(',');
  const cached=glyphs.get(id);
  if(cached)return cached;
  const surface=document.createElement('canvas');
  surface.width=width;surface.height=height;
  const ctx=surface.getContext('2d',{willReadFrequently:true});
  ctx.drawImage(image,x,y,width,height,0,0,width,height);
  const pixels=ctx.getImageData(0,0,width,height);
  for(let i=0;i<pixels.data.length;i+=4)for(let channel=0;channel<3;channel++)
    pixels.data[i+channel]=Math.round(pixels.data[i+channel]*color[channel]/255);
  ctx.putImageData(pixels,0,0);
  if(glyphs.size>=256)glyphs.delete(glyphs.keys().next().value);
  glyphs.set(id,surface);
  return surface;
}

function drawBackground(ctx, owner, [x,y,width,height], settings, room, profile, paint) {
  const base=settings.background??room.background;
  const gradient=profile==='two-bit'?null:settings.backgroundGradient;
  if(!gradient){
    ctx.fillStyle=paint(base,true);
    ctx.fillRect(0,0,width,height);
    return;
  }
  const json=JSON.stringify(gradient);
  let cached=gradients.get(owner);
  if(!cached){
    cached={surface:document.createElement('canvas')};
    gradients.set(owner,cached);
  }
  // Keep a camera-aligned region in memory so scrolling reuses the same pixels.
  const margin=64, left=Math.floor(x/margin)*margin, top=Math.floor(y/margin)*margin;
  const rasterWidth=width+margin, rasterHeight=height+margin;
  const key=JSON.stringify([left,top,rasterWidth,rasterHeight,room.width,room.height,base,json,profile]);
  if(cached.key!==key){
    let pixels=room_gradient_region(rasterWidth,rasterHeight,left,top,room.width,room.height,json,base);
    if(profile) pixels=display_colors(profile,pixels);
    const surface=cached.surface;
    if(surface.width!==rasterWidth)surface.width=rasterWidth;
    if(surface.height!==rasterHeight)surface.height=rasterHeight;
    surface.getContext('2d').putImageData(new ImageData(new Uint8ClampedArray(pixels.buffer,pixels.byteOffset,pixels.byteLength),rasterWidth,rasterHeight),0,0);
    cached.key=key;
  }
  ctx.drawImage(cached.surface,x-left,y-top,width,height,0,0,width,height);
}

function bufferFor(cache,canvas,width,height){
  if(!cache.has(canvas))cache.set(canvas,document.createElement('canvas'));
  const buffer=cache.get(canvas);
  if(buffer.width!==width)buffer.width=width;
  if(buffer.height!==height)buffer.height=height;
  return buffer;
}
export function loadAtlas(atlas) {
  if (!images.has(atlas)) {
    images.set(atlas, (async () => {
      const image = new Image();
      const url = URL.createObjectURL(new Blob([atlas.png], { type:'image/png' }));
      try {
        image.src = url;
        await image.decode();
        return image;
      } catch {
        throw Error('Cannot read the room atlas');
      } finally {
        URL.revokeObjectURL(url);
      }
    })());
  }
  return images.get(atlas);
}

function drawShapes(ctx,shapes,origin,convert){
  if(!shapes?.length)return;
  ctx.save();
  ctx.translate(-origin[0],-origin[1]);
  const css=color=>'#'+convert(color).toString(16).padStart(8,'0');
  let fillColor=-1,strokeColor=-1,lineWidth=-1;
  for(const shape of shapes){
    const {kind,coords,fill,stroke,width}=shape;
    const [x,y,a,b,c,d]=coords;
    if(fillColor!==fill){ctx.fillStyle=css(fill);fillColor=fill;}
    if(strokeColor!==stroke){ctx.strokeStyle=css(stroke);strokeColor=stroke;}
    if(lineWidth!==width){ctx.lineWidth=width||1;lineWidth=width;}
    if(kind==='rect'){
      if(fill&255)ctx.fillRect(x,y,a,b);
      if(width&&(stroke&255))ctx.strokeRect(x,y,a,b);
      continue;
    }
    if(kind==='point'){
      if(width&&(stroke&255)){ctx.fillStyle=css(stroke);ctx.fillRect(x-width/2,y-width/2,width,width);fillColor=-1;}
      continue;
    }
    ctx.beginPath();
    if(kind==='ellipse')ctx.ellipse(x,y,Math.abs(a)*.5,Math.abs(b)*.5,0,0,2*Math.PI);
    else{
      ctx.moveTo(x,y);ctx.lineTo(a,b);
      if(kind==='triangle'){ctx.lineTo(c,d);ctx.closePath();}
    }
    if(kind!=='line'&&(fill&255))ctx.fill();
    if(width&&(stroke&255))ctx.stroke();
  }
  ctx.restore();
}

function drawMinimap(ctx,map,snapshot,width,height,paint){
  if(!map || snapshot.menu || snapshot.dialog)return;
  const mode=snapshot.gameSettings?.minimap??map.mode;
  if(mode==='off')return;
  const explored=new Set(snapshot.explored??[]);
  const visible=new Map(Object.entries(map.rooms).filter(([id])=>mode==='world'||explored.has(id)));
  if(!visible.size)return;
  const rooms=[...visible.values()];
  let left=Infinity,top=Infinity,right=-Infinity,bottom=-Infinity;
  for(const [x,y,w,h] of rooms){left=Math.min(left,x);top=Math.min(top,y);right=Math.max(right,x+w);bottom=Math.max(bottom,y+h);}
  const scale=Math.min(3,64/Math.max(1,right-left),42/Math.max(1,bottom-top));
  const w=Math.ceil((right-left)*scale),h=Math.ceil((bottom-top)*scale),x0=width-w-7,y0=height-h-7;
  const point=(x,y)=>[Math.round(x0+(x-left)*scale),Math.round(y0+(y-top)*scale)];
  ctx.fillStyle=paint('#181825dd',true);
  ctx.fillRect(x0-3,y0-3,w+6,h+6);
  ctx.strokeStyle=paint('#888aa7');
  ctx.beginPath();
  for(const [a,b] of map.edges){
    const p=visible.get(a), q=visible.get(b);
    if(!p||!q)continue;
    ctx.moveTo(...point(p[0]+p[2]/2,p[1]+p[3]/2));
    ctx.lineTo(...point(q[0]+q[2]/2,q[1]+q[3]/2));
  }
  ctx.stroke();
  for(const [id,[x,y,w,h]] of visible){
    const [vx,vy]=point(x,y), tw=Math.max(1,Math.round(w*scale)),th=Math.max(1,Math.round(h*scale));
    ctx.fillStyle=paint(id===snapshot.room?'#f9e2af':'#292c40');
    ctx.fillRect(vx,vy,tw,th);
    ctx.strokeStyle=paint(id===snapshot.room?'#fff1bc':'#a6adc8');
    if(tw>1&&th>1)ctx.strokeRect(vx+.5,vy+.5,tw-1,th-1);
  }
}

export function drawRoom(canvas, cart, snapshot, atlasImages, showGrid=false, presentation, runPasses=runShaderPipeline) {
  const room = cart?.rooms[snapshot?.room];
  const atlas = cart?.atlases[snapshot?.room];
  const image = atlasImages[snapshot?.room];
  if (!room || !atlas || !image) return;
  const box = canvas.parentElement.getBoundingClientRect();
  const settings=snapshot.roomSettings??{};
  const player=snapshot.actors.find(actor=>actor.player===0);
  const focus=snapshot.focus??(player?[player.x,player.y]:[room.width/2,room.height/2]);
  const axes=snapshot.loopAxes??[];
  const offsets=(axes[0]?[-room.width,0,room.width]:[0]).flatMap(dx=>
    (axes[1]?[-room.height,0,room.height]:[0]).map(dy=>[dx,dy]));
  const localView=cameraView(snapshot.gameSettings?.display??cart.camera??{},room,atlas,[box.width,box.height],focus,settings.zoom,settings.cameraHeight,false,axes,settings.loopCameraEntry);
  const [x,y,width,height]=(settings.scrollDistance!=null||presentation&&(cart.runtimeAbi>=15||axes.includes(true)))&&snapshot.viewport
    ? snapshot.viewport : [localView.x,localView.y,localView.width,localView.height];
  const {resolution}=localView;
  const roomCoordinates=[x,y,room.width,room.height];
  const roomPipeline=settings.shaderPipeline;
  const displayPipeline=snapshot.gameSettings?.postprocessing;
  const shader=roomPipeline?null:settings.shader??room.shader;
  const cellDisplay=cart.runtimeAbi>=displayCellsAbi&&(cart.displayMode==='ascii'||cart.displayMode==='pixel');
  const pixelGrid=cellDisplay&&cart.displayMode==='pixel';
  const hd=cellDisplay||roomPipeline?0:shader?(shader.kind==='hd'?shader.strength:0):room.hd;
  const ripple=roomPipeline?null:shader?(shader.kind==='ripple'&&shader.strength>0?[Math.ceil(shader.strength*.12),32,1]:null):room.ripple;
  const scale=hd>0?2:1;
  canvas.dataset.viewWidth=width;canvas.dataset.viewHeight=height;
  const [baseWidth,baseHeight]=resolution??[width,height];
  const displayWidth=baseWidth*scale, displayHeight=baseHeight*scale;
  const dpr=globalThis.devicePixelRatio||1;
  const x0=Math.round(box.left*dpr), y0=Math.round(box.top*dpr);
  const areaWidth=Math.round(box.right*dpr)-x0, areaHeight=Math.round(box.bottom*dpr)-y0;
  const outputSize=presentation?gamePixelSize(baseWidth,baseHeight,Math.min(4096,areaWidth),Math.min(4096,areaHeight)):undefined;
  const physicalGrid=pixelGrid&&outputSize&&outputSize[0]>=width&&outputSize[1]>=height;
  const asciiShader='@display/ascii';
  const physicalAscii=cellDisplay&&!pixelGrid&&cart.shaders?.[asciiShader]&&outputSize;
  const outputWidth=physicalGrid||physicalAscii?outputSize[0]:displayWidth*(cellDisplay&&(!pixelGrid||!outputSize)?cellSize:1);
  const outputHeight=physicalGrid||physicalAscii?outputSize[1]:displayHeight*(cellDisplay&&(!pixelGrid||!outputSize)?cellSize:1);
  if(canvas.width!==outputWidth)canvas.width=outputWidth;
  if(canvas.height!==outputHeight)canvas.height=outputHeight;
  const logical=cellDisplay?bufferFor(logicalDisplays,canvas,width,height):canvas;
  const frame=cellDisplay||displayWidth===width*scale&&displayHeight===height*scale
    ? logical : bufferFor(frameBuffers,canvas,width*scale,height*scale);
  const scene=scale===2?bufferFor(sceneBuffers,canvas,width,height):frame;
  let ctx=scene.getContext('2d',cellDisplay?{willReadFrequently:true}:undefined);
  const profile=cart.colorProfile==='original'?null:cart.colorProfile;
  const convert=(rgba,paper=false)=>profile?display_color(profile,rgba>>>0,paper)>>>0:rgba>>>0;
  const paint=(hex,paper=false)=>{
    if(!profile||!hex?.startsWith('#'))return hex;
    const rgba=Number.parseInt(hex.slice(1)+(hex.length===7?'ff':''),16);
    return '#'+convert(rgba,paper).toString(16).padStart(8,'0');
  };
  const ascii=cart.displayMode==='ascii'&&!cellDisplay, grid=ascii?8:cellDisplay||cart.displayMode==='pixel'?1:0;
  const snap=value=>grid?Math.round(value/grid)*grid:value;
  function artwork(rect,left,top,w,h,originX=0,originY=0){
    if(!grid){ctx.drawImage(image,...rect,left,top,w,h);return;}
    const px=snap(left-originX)+originX,py=snap(top-originY)+originY;
    // Terminal cells are fixed-size, including the padding at an image's edge.
    const dw=ascii?rect[2]:snap(left+w-originX)+originX-px;
    const dh=ascii?rect[3]:snap(top+h-originY)+originY-py;
    if(dw>0&&dh>0)ctx.drawImage(image,...rect,px,py,dw,dh);
  }
  const shapes=snapshot.shapes??[];
  const backgroundShapes=[],hudShapes=[],foregroundShapes=[],layeredShapes=new Map();
  for(const shape of shapes){
    if(shape.hud)hudShapes.push(shape);
    else if(shape.background)backgroundShapes.push(shape);
    else if(shape.z==null)foregroundShapes.push(shape);
    else{
      if(!layeredShapes.has(shape.z))layeredShapes.set(shape.z,[]);
      layeredShapes.get(shape.z).push(shape);
    }
  }
  const byZ=(a,b)=>(a.z??0)-(b.z??0);
  ctx.setTransform(1,0,0,1,0,0);
  ctx.imageSmoothingEnabled = false;
  drawBackground(ctx,canvas,[x,y,width,height],settings,room,profile,paint);
  const backdrop=settings.backgroundImage==null ? room.baked.find(layer=>layer.image==='room/background') :
    settings.backgroundImage ? {image:'room/background/'+settings.backgroundImage,
      width:room.width,height:room.height,parallax:settings.backgroundScroll} : null;
  if(backdrop){
    const rect=atlas.entries[backdrop.image], scroll=backdrop.parallax??1;
    const [left,top,zoom]=settings.backgroundTransform??[0,0,1];
    if(rect)for(const [dx,dy] of offsets)if(scroll||!dx&&!dy)artwork(rect,(backdrop.x??0)+left-(x-dx)*scroll,(backdrop.y??0)+top-(y-dy)*scroll,
      (backdrop.width*scroll+width*(1-scroll))*zoom,(backdrop.height*scroll+height*(1-scroll))*zoom);
  }
  for(const sprite of Object.values(snapshot.backgroundSprites??{})){
    const rect=atlas.entries[sprite.image];
    if(!rect)continue;
    const [left,top]=sprite.offset;
    for(const [dx,dy] of offsets)if(sprite.parallax||!dx&&!dy)artwork(rect,Math.round(left-(x-dx)*sprite.parallax),Math.round(top-(y-dy)*sprite.parallax),
      rect[2]*sprite.scale,rect[3]*sprite.scale);
  }
  drawShapes(ctx,backgroundShapes.sort(byZ),[x,y],convert);
  const backgroundResult=runPasses(canvas,'background',scene,cart.shaders,settings.backgroundShaders,snapshot.tick,undefined,roomCoordinates);
  if(backgroundResult.image){
    ctx.drawImage(backgroundResult.image,0,0);
    backgroundResult.image.close?.();
  }
  ctx.translate(-x,-y);
  const render=room.baked.filter(layer=>layer.image!=='room/background').flatMap(layer=>layer.parallax===0?[layer]:
    offsets.map(([dx,dy])=>dx||dy?{...layer,x:(layer.x??0)+dx*(layer.parallax??1),y:(layer.y??0)+dy*(layer.parallax??1)}:layer));
  const ySort=settings.ySort??room.ySort;
  const visible=(left,top,w,h)=>left<x+width+grid&&left+w>x-grid&&top<y+height+grid&&top+h>y-grid;
  for(const original of snapshot.actors)for(const [dx,dy] of offsets){
    const actor=dx||dy?{...original,x:original.x+dx,y:original.y+dy,
      shadow:original.shadow&&{...original.shadow,rect:[original.shadow.rect[0]+dx,original.shadow.rect[1]+dy,...original.shadow.rect.slice(2)]}}:original;
    const {shadow}=actor;
    if(shadow?.placement==='ground'&&visible(...shadow.rect))render.push({layer:actor.layer,order:1,groundShadow:shadow});
    if(!visible(actor.x-actor.width,actor.y-actor.height,actor.width*2,actor.height*2)
      && !(shadow?.placement==='behind'&&visible(...shadow.rect)))continue;
    render.push({actor,layer:actor.layer,order:2,depth:ySort&&actor.image.startsWith('sprite/')?actor.y+actor.height/2:-Infinity});
  }
  for(const [layer,shapes] of layeredShapes)render.push({layer,order:3,shapes});
  render.sort((a,b)=>a.layer-b.layer || (a.order??0)-(b.order??0)
    || (ySort&&a.order===2?a.depth-b.depth||0:0));
  for (const item of render) {
    const entry=item.actor??item;
    if(entry.shapes){
      drawShapes(ctx,entry.shapes,[0,0],convert);
      continue;
    }
    if(entry.groundShadow){
      const {rect:[left,top,w,h],opacity}=entry.groundShadow;
      if(visible(left,top,w,h)){
        ctx.fillStyle='rgba(0,0,0,'+(opacity/100)+')';
        ctx.beginPath();
        ctx.ellipse(left+w/2,top+h/2,w/2,h/2,0,0,2*Math.PI);
        ctx.fill();
      }
      continue;
    }
    const rect = atlas.entries[entry.image];
    if (!item.order) {
      const scroll=entry.parallax??1, fixed=1-scroll;
      const left=(entry.x??0)+x*fixed, top=(entry.y??0)+y*fixed;
      const w=(entry.width??rect?.[2])*scroll+width*fixed;
      const h=(entry.height??rect?.[3])*scroll+height*fixed;
      if (rect && visible(left,top,w,h)) {
        artwork(rect,left,top,w,h,x,y);
      }
      continue;
    }
    const shadow=entry.shadow?.placement==='behind'?entry.shadow:null;
    if (!rect) {
      ctx.fillStyle = paint('#ffc875');
      ctx.fillRect(entry.x-2,entry.y-2,4,4);
      continue;
    }
    if(shadow&&!ascii){
      const [left,top,w,h]=shadow.rect;
      ctx.save();
      ctx.globalAlpha=shadow.opacity/100;
      ctx.filter='brightness(0)';
      ctx.translate(left+w/2,top+h/2);
      ctx.rotate(entry.angle || 0);
      ctx.scale(entry.facing < 0 ? -1 : 1,entry.flip_y ? -1 : 1);
      ctx.drawImage(image,...rect,-w/2,-h/2,w,h);
      ctx.restore();
    }
    const angle=entry.angle||0;
    if(ascii||!angle&&!(entry.facing<0)&&!entry.flip_y){
      artwork(rect,Math.round(entry.x-entry.width/2),Math.round(entry.y-entry.height/2),entry.width,entry.height,x,y);
      continue;
    }
    ctx.save();
    ctx.translate(
      angle?Math.round(entry.x):Math.round(entry.x-entry.width/2)+entry.width/2,
      angle?Math.round(entry.y):Math.round(entry.y-entry.height/2)+entry.height/2,
    );
    if(angle)ctx.rotate(angle);
    ctx.scale(entry.facing < 0 ? -1 : 1,entry.flip_y ? -1 : 1);
    ctx.drawImage(image,...rect,-entry.width/2,-entry.height/2,entry.width,entry.height);
    ctx.restore();
  }
  if (showGrid&&!pixelGrid) {
    ctx.strokeStyle = '#d1bad42e';
    ctx.beginPath();
    for (let x = 0; x < room.width; x += room.size) { ctx.moveTo(x+.5,0); ctx.lineTo(x+.5,room.height); }
    for (let y = 0; y < room.height; y += room.size) { ctx.moveTo(0,y+.5); ctx.lineTo(room.width,y+.5); }
    ctx.stroke();
  }
  for(const batch of snapshot.particles??[]){
    if(!batch.points.length)continue;
    ctx.fillStyle=paint('#'+batch.color.toString(16).padStart(6,'0'));
    for(const [px,py] of batch.points)ctx.fillRect(px,py,batch.size,batch.size);
  }
  for(const actor of snapshot.actors){
    const bar=actor.healthBar;
    if(!bar||!visible(...bar.rect))continue;
    const [left,top,w,h]=bar.rect;
    ctx.fillStyle=paint('#'+bar.track.toString(16).padStart(6,'0'));
    ctx.fillRect(left,top,w,h);
    ctx.fillStyle=paint('#'+bar.fill.toString(16).padStart(6,'0'));
    ctx.fillRect(left+1,top+1,Math.round((w-2)*bar.fraction),h-2);
  }
  ctx.setTransform(1,0,0,1,0,0);
  if(ripple?.[0]){
    const [amplitude,wavelength,speed]=ripple;
    const phase=(snapshot.tick%60)*speed/60;
    const gpu=postprocess(scene,width,height,0,[amplitude,wavelength,phase,y]);
    if(gpu)ctx.drawImage(gpu,0,0);
    else{
      const buffer=bufferFor(rippleBuffers,canvas,width,height);
      buffer.getContext('2d').drawImage(scene,0,0);
      for(let row=0;row<height;){
        const roomRow=y+row;
        const parity=roomRow&1;
        const band=Math.min(2-parity,height-row);
        const shift=Math.round(amplitude*Math.sin(2*Math.PI*((roomRow-parity)/wavelength+phase)));
        if(shift){
          ctx.drawImage(buffer,0,row,width,band,shift,row,width,band);
          if(shift>0)ctx.drawImage(buffer,0,row,1,band,0,row,shift,band);
          if(shift<0)ctx.drawImage(buffer,width-1,row,1,band,width+shift,row,-shift,band);
        }
        row+=band;
      }
    }
  }
  if(!roomPipeline&&(!shader||shader.strength>0)){
    const prefix=shader?'shader/'+shader.kind+'/':'post/';
    if(shader)ctx.globalAlpha=shader.strength/100;
    for(const layer of shaderMaskLayers){
      const r=atlas.entries[prefix+layer];
      if(!r)continue;
      if(layer==='screen'&&['fog','volumetric','lens_flare'].includes(shader?.kind)){
        ctx.drawImage(image,...r,-x,-y,room.width,room.height);
      }else{
        ctx.drawImage(image,r[0],r[1],layer==='columns'?width:r[2],layer==='rows'?height:r[3],0,0,width,height);
      }
    }
    if(shader){
      ctx.globalAlpha=1;
      const direction=shader.kind==='wind'?settings.windDirection:settings.weatherDirection;
      drawWeather(ctx,shader,[x,y,width,height],snapshot.tick,direction);
    }
  }
  drawShapes(ctx,foregroundShapes,[x,y],convert);
  const roomResult=runPasses(canvas,'room',scene,cart.shaders,roomPipeline,snapshot.tick,undefined,roomCoordinates);
  if(roomResult.image){
    ctx.drawImage(roomResult.image,0,0);
    roomResult.image.close?.();
  }
  if(scale===2){
    const gpu=postprocess(scene,width,height,hd);
    const pixels=gpu?null:ctx.getImageData(0,0,width,height).data;
    ctx=frame.getContext('2d');
    ctx.setTransform(1,0,0,1,0,0);
    ctx.imageSmoothingEnabled=false;
    if(gpu)ctx.drawImage(gpu,0,0);
    else{
      const result=hd_frame(pixels,width,height,hd);
      ctx.putImageData(new ImageData(new Uint8ClampedArray(result.buffer,result.byteOffset,result.length),width*2,height*2),0,0);
    }
  }
  if(!showGrid){
    ctx.setTransform(scale,0,0,scale,0,0);
    drawShapes(ctx,hudShapes.sort(byZ),[0,0],convert);
    drawMinimap(ctx,cart.minimap,snapshot,width,height,paint);
    for(const sprite of Object.values(snapshot.hudSprites??{})){
      const rect=atlas.entries[sprite.image];
      if(!rect)continue;
      const w=rect[2]*sprite.scale,h=rect[3]*sprite.scale;
      const [x,y]=sprite.offset,anchor=sprite.anchor;
      const px=anchor.endsWith('right')?width-w-x:anchor.endsWith('center')?Math.floor((width-w)/2)+x:x;
      const py=anchor.startsWith('bottom')?height-h-y:anchor.startsWith('center')?Math.floor((height-h)/2)+y:y;
      artwork(rect,px,py,w,h);
    }
  }
  if (!showGrid && atlas.entries['ui/font']) {
    ctx.setTransform(scale,0,0,scale,0,0);
    const painters=new Map();
    function fontPainter(name){
      if(painters.has(name))return painters.get(name);
      const sheet='ui/font';
      const named=name&&cart.fonts?.[name],entry=named&&atlas.entries[sheet+'/'+name];
      const font=entry||atlas.entries[sheet];
      const layout=entry?named.layout:cart.fontLayout;
      const glyphs=entry?named.glyphs:cart.fontGlyphs;
      const glyphWidth=layout?.width??6, glyphHeight=layout?.height??8, glyphColumns=layout?.columns??16;
      const fallback=layout?atlas.entries[sheet+'-fallback']:font;
      const fallbackGlyphs=layout?cart.fontFallbackGlyphs:glyphs;
      const maskedFont=atlas.entries[entry?'ui/font-mask/'+name:'ui/font-mask'];
      const maskedFallback=layout?atlas.entries['ui/font-mask-fallback']:maskedFont;
      const text=(line,x,y,color)=>{
        color??=cart.defaultTextColor;
        const mask=Boolean(color&&maskedFont);
        if(color&&(mask||profile==='grayscale')){
          const rgba=convert((color[0]<<24)|(color[1]<<16)|(color[2]<<8)|255);
          color=[rgba>>>24,(rgba>>>16)&255,(rgba>>>8)&255];
        }
        const tint=(mask||!profile||profile==='grayscale')&&color?.some(channel=>channel!==255);
        for(const ch of line){
          const custom=layout ? glyphs?.[ch]??glyphs?.[ch.toUpperCase()]??glyphs?.[ch.toLowerCase()] : undefined;
          const code=ch.codePointAt(0);
          const i=custom??(code>=32&&code<127?code-32:fallbackGlyphs?.[ch]??31);
          const sheet=custom==null?(mask?maskedFallback??fallback:fallback):(mask?maskedFont:font);
          const [cellWidth,cellHeight,columns]=custom==null?[6,8,16]:[glyphWidth,glyphHeight,glyphColumns];
          if(sheet){
            const left=sheet[0]+i%columns*cellWidth,top=sheet[1]+Math.floor(i/columns)*cellHeight;
            if(tint)ctx.drawImage(tintedGlyph(image,left,top,cellWidth,cellHeight,color),x,y,glyphWidth,glyphHeight);
            else ctx.drawImage(image,left,top,cellWidth,cellHeight,x,y,glyphWidth,glyphHeight);
          }
          x+=glyphWidth;
        }
      };
      const painter={text,glyphWidth,glyphHeight};
      painters.set(name,painter);
      return painter;
    }
    const defaultFont=fontPainter(snapshot.hudFont??'');
    const {glyphWidth,glyphHeight}=defaultFont;
    const text=(line,x,y)=>defaultFont.text(line,x,y,settings.textColor);
    for(const entry of Object.values(snapshot.hudText??{})){
      const paint=fontPainter(entry.font||snapshot.hudFont||'');
      const lines=entry.value.split('\n');
      const [x,y]=entry.offset,anchor=entry.anchor;
      const textHeight=lines.length*paint.glyphHeight;
      let py=anchor.startsWith('bottom')?height-textHeight-y:anchor.startsWith('center')?Math.floor((height-textHeight)/2)+y:y;
      for(const line of lines){
        const textWidth=[...line].length*paint.glyphWidth;
        const px=anchor.endsWith('right')?width-textWidth-x:anchor.endsWith('center')?Math.floor((width-textWidth)/2)+x:x;
        if(py>-paint.glyphHeight&&py<height)paint.text(line,px,py,entry.color);
        py+=paint.glyphHeight;
      }
    }
    for(const [id,[x,y]] of Object.entries(snapshot.icons??{})){
      const r=atlas.entries['ui/item/'+id];if(r)artwork(r,x,y,r[2],r[3]);
    }
    let y=2;
    ctx.fillStyle=paint('#262334',true);
    for(const [label,value] of Object.entries(snapshot.counters??{})){
      const line=label+' '+value;
      ctx.fillRect(2,y,[...line].length*glyphWidth+4,glyphHeight+1);text(line,4,y);y+=glyphHeight+2;
    }
    for(const [label,[value,max]] of Object.entries(snapshot.bars??{})){
      text(label,4,y);y+=glyphHeight;ctx.fillStyle=paint('#262334',true);ctx.fillRect(2,y,64,5);
      ctx.fillStyle=paint('#92dac4');ctx.fillRect(3,y+1,62*value/max,3);y+=7;
    }
    ctx.fillStyle=paint('#262334',true);
    if(snapshot.dialog || snapshot.menu){
      const columns=Math.max(1,Math.floor((width-8)/glyphWidth));
      const visibleRows=Math.max(1,Math.floor((height-10)/glyphHeight));
      let lines;
      if(snapshot.menu){
        const {title,options,selected,controls}=snapshot.menu, rows=Math.max(1,Math.min(8,visibleRows-2)), start=Math.max(0,selected-rows+1);
        const clip=value=>[...value].slice(0,columns).join('');
        lines=[clip(title),...options.slice(start,start+rows).map((label,i)=>clip((i+start===selected?'> ':'  ')+label)), clip(controls)];
      }else lines=[...dialogue_lines(snapshot.dialog,columns).split('\n').slice(0,Math.max(1,visibleRows-1)),snapshot.dialogControls??'A: Continue'];
      const screen=snapshot.menu?.fullScreen;
      const inset=screen?Math.max(4,Math.floor((width-Math.max(...lines.map(line=>[...line].length))*glyphWidth)/2)):4;
      y=Math.max(0,screen?Math.floor((height-lines.length*glyphHeight)/2):height-lines.length*glyphHeight-10);
      if(screen){ctx.fillStyle=paint('#101a23',true);ctx.fillRect(0,0,width,height);}
      else ctx.fillRect(1,y,width-2,height-y-1);
      for(const line of lines){text(line,inset,y+1);y+=glyphHeight;}
    }
  }
  if(frame!==logical){
    const display=logical.getContext('2d');
    display.setTransform(1,0,0,1,0,0);
    display.imageSmoothingEnabled=false;
    display.fillStyle='#0e0e16';
    display.fillRect(0,0,displayWidth,displayHeight);
    display.drawImage(frame,...fitFrame(width,height,displayWidth,displayHeight));
  }
  if(pixelGrid){
    const pitch=outputSize&&!physicalGrid?1:Math.max(1,Math.floor(Math.min(outputWidth/width,outputHeight/height)));
    const cw=width*pitch,ch=height*pitch;
    const display=canvas.getContext('2d');
    display.imageSmoothingEnabled=false;
    display.fillStyle='#0e0e16';
    display.fillRect(0,0,outputWidth,outputHeight);
    if(cw<=outputWidth&&ch<=outputHeight){
      const left=Math.floor((outputWidth-cw)/2),top=Math.floor((outputHeight-ch)/2);
      display.drawImage(logical,left,top,cw,ch);
      if(pitch>=3){
        display.fillStyle=paint(settings.background??room.background??'#171829',true);
        for(let column=pitch-1;column<cw;column+=pitch)display.fillRect(left+column,top,1,ch);
        for(let row=pitch-1;row<ch;row+=pitch)display.fillRect(left,top+row,cw,1);
      }
    }else display.drawImage(logical,...fitFrame(cw,ch,outputWidth,outputHeight));
  }else if(cellDisplay){
    const cw=width*cellSize,ch=height*cellSize;
    const destination=fitFrame(cw,ch,outputWidth,outputHeight);
    let glyphs;
    if(cart.shaders?.[asciiShader]){
      const rgba=(color)=>Number.parseInt(paint(color,true).slice(1,7),16);
      const rgb=(color)=>[color>>>16,(color>>>8)&255,color&255].map(channel=>channel/255);
      const uniforms=new Float32Array(12);
      uniforms.set([width,height]);
      uniforms.set(rgb(rgba('#ffffff')),4);
      uniforms.set(rgb(rgba('#000000')),8);
      glyphs=runPasses(canvas,'ascii',logical,cart.shaders,
        [{shader:asciiShader,uniforms:new Uint32Array(uniforms.buffer)}],snapshot.tick,destination.slice(2)).image;
    }
    const display=canvas.getContext('2d');
    display.imageSmoothingEnabled=false;
    if(glyphs){
      display.fillStyle='#0e0e16';
      display.fillRect(0,0,outputWidth,outputHeight);
      display.drawImage(glyphs,...destination);
      glyphs.close?.();
    }else{
      const cells=cw===outputWidth&&ch===outputHeight?canvas:bufferFor(cellBuffers,canvas,cw,ch);
      const pixels=logical.getContext('2d',{willReadFrequently:true}).getImageData(0,0,width,height).data;
      const rgba=display_cells_frame(pixels,width,height,true,profile??'original',settings.background??room.background??'#171829',cellSize);
      cells.getContext('2d').putImageData(new ImageData(new Uint8ClampedArray(rgba.buffer,rgba.byteOffset,rgba.byteLength),cw,ch),0,0);
      if(cells!==canvas){
        display.fillStyle='#0e0e16';
        display.fillRect(0,0,outputWidth,outputHeight);
        display.drawImage(cells,...destination);
      }
    }
  }
  const displayResult=runPasses(canvas,'display',canvas,cart.shaders,displayPipeline,snapshot.tick,outputSize);
  const rendered=displayResult.image;
  if(presentation && outputSize){
    const [w,h]=outputSize, left=x0+Math.floor((areaWidth-w)/2), top=y0+Math.floor((areaHeight-h)/2);
    positionPixels(canvas,box,left,top,w,h,dpr);
    positionPixels(presentation,box,left,top,w,h,dpr);
    const display=paintPixels(presentation,canvas,w,h);
    if(rendered)display.drawImage(rendered,0,0,w,h);
    canvas.style.opacity='0';
    presentation.hidden=false;
  }else if(rendered){
    const display=canvas.getContext('2d');
    display.setTransform(1,0,0,1,0,0);
    display.imageSmoothingEnabled=false;
    display.drawImage(rendered,0,0,outputWidth,outputHeight);
  }
  rendered?.close?.();
  return backgroundResult.status??roomResult.status??displayResult.status??'';
}
