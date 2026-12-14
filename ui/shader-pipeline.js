import {drawWeather} from './room-weather.js';

const vertexSource = `
struct Out {
  @builtin(position) position: vec4<f32>,
  @location(0) color: vec4<f32>,
  @location(1) uv: vec2<f32>,
}
@vertex fn fullscreen(@builtin(vertex_index) index: u32) -> Out {
  let uv = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
  return Out(vec4<f32>(uv * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0), 0.0, 1.0),
    vec4<f32>(1.0), uv);
}
`;
const upscale = {title:'Scale display', samplesScreen:true, wgsl:`
@group(0) @binding(0) var screen: texture_2d<f32>;
@group(0) @binding(1) var nearest: sampler;
@fragment fn waffle_fragment(@location(1) uv: vec2<f32>) -> @location(0) vec4<f32> {
  return textureSample(screen, nearest, uv);
}`};

let deviceState, recoveries=0;
function getDevice() {
  if (deviceState) return deviceState;
  const state = deviceState = {status:'Compiling shaders…'};
  if (!globalThis.navigator?.gpu) {
    state.status = 'Custom shaders need WebGPU in this player.';
    return state;
  }
  (async () => {
    const adapter = await navigator.gpu.requestAdapter();
    if (!adapter) throw Error('A WebGPU adapter is unavailable.');
    const device = await adapter.requestDevice();
    state.device = device;
    state.vertex = device.createShaderModule({code:vertexSource});
    state.sampler = device.createSampler({magFilter:'nearest',minFilter:'nearest'});
    state.programs = new WeakMap();
    state.status = '';
    device.lost.then(() => {
      if(deviceState!==state)return;
      if(recoveries++===0)deviceState=undefined;
      else{
        state.device=undefined;
        state.status='The WebGPU device was lost.';
      }
    });
  })().catch(error => state.status = error.message);
  return state;
}

function programFor(gpu, definition) {
  const cached = gpu.programs.get(definition);
  if (cached) return cached;
  const program = {status:'Compiling shaders…'};
  gpu.programs.set(definition, program);
  const {device, vertex} = gpu;
  (async () => {
    const entries = [];
    if (definition.samplesScreen) {
      entries.push({binding:0,visibility:GPUShaderStage.FRAGMENT,texture:{sampleType:'float'}});
      entries.push({binding:1,visibility:GPUShaderStage.FRAGMENT,sampler:{type:'filtering'}});
    }
    if (definition.uniformSize)
      entries.push({binding:2,visibility:GPUShaderStage.FRAGMENT,buffer:{type:'uniform',minBindingSize:definition.uniformSize}});
    const bindings = device.createBindGroupLayout({entries});
    const module = device.createShaderModule({code:definition.wgsl,label:definition.title});
    const pipeline = await device.createRenderPipelineAsync({
      label:definition.title, layout:device.createPipelineLayout({bindGroupLayouts:[bindings]}),
      vertex:{module:vertex,entryPoint:'fullscreen'},
      fragment:{module,entryPoint:'waffle_fragment',targets:[{format:'rgba8unorm'}]},
      primitive:{topology:'triangle-list'},
    });
    program.layout = bindings;
    program.pipeline = pipeline;
    program.status = '';
  })().catch(error => program.status = (definition.title||'Shader')+' — '+error.message);
  return program;
}

export function previewShaderStatus(definition) {
  const gpu=getDevice();
  return gpu.device?programFor(gpu,definition).status:gpu.status;
}

const stages = new WeakMap();
const texture = (device,width,height)=>device.createTexture({size:[width,height],format:'rgba8unorm',
  usage:GPUTextureUsage.COPY_DST|GPUTextureUsage.RENDER_ATTACHMENT|GPUTextureUsage.TEXTURE_BINDING});

function stageFor(canvas, kind, gpu, width, height, source, scratch) {
  let pair = stages.get(canvas);
  if (!pair) stages.set(canvas,pair={});
  let stage = pair[kind];
  if (!stage || stage.device !== gpu.device) {
    const surface = new OffscreenCanvas(width,height);
    const context = surface.getContext('webgpu');
    if (!context) throw Error('WebGPU canvas rendering is unavailable.');
    stage = pair[kind] = {surface,context,device:gpu.device,slots:[]};
  }
  if (stage.width !== width || stage.height !== height || stage.sourceWidth !== source.width || stage.sourceHeight !== source.height) {
    stage.surface.width = stage.width = width;
    stage.surface.height = stage.height = height;
    stage.context.configure({device:gpu.device,format:'rgba8unorm',alphaMode:'opaque',
      usage:GPUTextureUsage.RENDER_ATTACHMENT|GPUTextureUsage.COPY_SRC});
    for (const texture of stage.textures??[]) texture.destroy();
    stage.input?.destroy();
    stage.sourceWidth=source.width;
    stage.sourceHeight=source.height;
    stage.input=source.width===width&&source.height===height?null:texture(gpu.device,source.width,source.height);
    stage.textures=[texture(gpu.device,width,height)];
    stage.views=[stage.textures[0].createView()];
    stage.inputView=stage.input?.createView();
    for (const slot of stage.slots) slot?.buffer?.destroy();
    stage.slots.length = 0;
  }
  if(scratch&&stage.textures.length===1){
    stage.textures.push(texture(gpu.device,width,height));
    stage.views.push(stage.textures[1].createView());
  }
  return stage;
}

function bindStage(stage, gpu, definition, program, index, sourceIndex) {
  let slot = stage.slots[index];
  if (slot?.program === program && slot.sourceIndex === sourceIndex) return slot;
  slot?.buffer?.destroy();
  const entries = [];
  if (definition.samplesScreen)
    entries.push({binding:0,resource:sourceIndex<0?stage.inputView:stage.views[sourceIndex]}, {binding:1,resource:gpu.sampler});
  const buffer = definition.uniformSize ? gpu.device.createBuffer({
    size:definition.uniformSize,usage:GPUBufferUsage.UNIFORM|GPUBufferUsage.COPY_DST,
  }) : null;
  if (buffer) entries.push({binding:2,resource:{buffer}});
  return stage.slots[index] = {
    program,sourceIndex,buffer,
    words:buffer?new Uint32Array(definition.uniformSize/4):null,
    group:gpu.device.createBindGroup({layout:program.layout,entries}),
  };
}

function writeUniforms(queue, slot, definition, data, width, height, tick, room) {
  if (!slot.buffer) return;
  slot.words.fill(0);
  slot.words.set(data.slice(0,slot.words.length));
  const floats = new Float32Array(slot.words.buffer);
  const [x,y,roomWidth,roomHeight]=room??[0,0,width,height];
  for (const param of definition.parameters) {
    const offset = param.offset/4;
    if (param.automatic==='resolution') { floats[offset]=width;floats[offset+1]=height; }
    if (param.automatic==='room_origin') { floats[offset]=x;floats[offset+1]=y; }
    if (param.automatic==='room_resolution') { floats[offset]=roomWidth;floats[offset+1]=roomHeight; }
    if (param.automatic==='time') floats[offset]=tick/60;
    if (param.automatic==='delta_time') floats[offset]=1/60;
  }
  queue.writeBuffer(slot.buffer,0,slot.words);
}

export function runShaderPipeline(owner, kind, source, shaders, passes, tick, size, room) {
  if (!passes?.length) return {};
  const fallback=status=>{
    const [width,height]=size??[source.width,source.height];
    const rain=passes.filter(pass=>pass.shader==='preset:rain'&&Object.hasOwn(shaders??{},pass.shader));
    if(!rain.length)return {status};
    let layer=stages.get(owner);
    if(!layer)stages.set(owner,layer={});
    const surface=layer.rainFallback??=owner.ownerDocument.createElement('canvas');
    if(surface.width!==width)surface.width=width;
    if(surface.height!==height)surface.height=height;
    const ctx=surface.getContext('2d');
    ctx.clearRect(0,0,width,height);
    ctx.imageSmoothingEnabled=false;
    ctx.drawImage(source,0,0,width,height);
    for(const pass of rain){
      const words=Uint32Array.from(pass.uniforms??[]);
      const floats=new Float32Array(words.buffer);
      const parameters=shaders[pass.shader].parameters;
      const get=(name,lane=0)=>{
        const param=parameters.find(param=>param.name===name);
        const value=param&&floats[param.offset/4+lane];
        return Number.isFinite(value)?value:param?.defaults?.[lane];
      };
      const strength=Math.round(Math.min(100,Math.max(0,get('strength')??55)));
      const tint=[0,1,2].map(lane=>Math.round(Math.min(1,Math.max(0,get('tint',lane)??0))*255));
      const speed=get('speed')??1,angle=get('direction')??96;
      const view=[room?.[0]??0,room?.[1]??0,width,height];
      drawWeather(ctx,{kind:'rain',strength},view,Math.round(tick*Math.abs(speed)),
        speed<0?angle+180:angle,`rgb(${tint.join(',')})`);
    }
    return {image:surface,...(rain.length<passes.length?{status}:{})};
  };
  const gpu = getDevice();
  if (!gpu.device) return fallback(gpu.status);
  const {device} = gpu;
  const pipeline = [];
  for (const pass of passes) {
    const definition = Object.hasOwn(shaders??{},pass.shader)?shaders[pass.shader]:null;
    if (!definition) return fallback('Missing shader '+pass.shader);
    const program = programFor(gpu,definition);
    if (!program.pipeline) return fallback(program.status);
    pipeline.push({definition,program,uniforms:pass.uniforms});
  }
  const [width,height] = size??[source.width,source.height];
  const scaling=width!==source.width||height!==source.height;
  if(scaling&&kind!=='ascii'){
    const program=programFor(gpu,upscale);
    if(!program.pipeline)return fallback(program.status);
    pipeline.unshift({definition:upscale,program});
  }
  try {
    const stage = stageFor(owner,kind,gpu,width,height,source,passes.length>1);
    if(pipeline[0].definition.samplesScreen)
      device.queue.copyExternalImageToTexture({source},{texture:stage.input??stage.textures[0]},[source.width,source.height]);
    const encoder = device.createCommandEncoder();
    for (const [index,{definition,program,uniforms}] of pipeline.entries()) {
      const from = (index-Number(scaling)) % 2;
      const slot = bindStage(stage,gpu,definition,program,index,from);
      writeUniforms(device.queue,slot,definition,uniforms,width,height,tick,room);
      const view = index===pipeline.length-1 ? stage.context.getCurrentTexture().createView() : stage.views[from<0?0:1-from];
      const commands = encoder.beginRenderPass({colorAttachments:[{view,clearValue:[0,0,0,1],loadOp:'clear',storeOp:'store'}]});
      commands.setPipeline(program.pipeline);
      commands.setBindGroup(0,slot.group);
      commands.draw(3);
      commands.end();
    }
    device.queue.submit([encoder.finish()]);
    return {image:stage.surface.transferToImageBitmap()};
  } catch (error) {
    return fallback(error.message);
  }
}
