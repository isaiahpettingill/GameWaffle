import {decodeFrame} from '../src/frame.mjs';
import assert from 'node:assert/strict';
import {cp,mkdtemp,readFile,rm} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {assetCatalog} from '../src/asset-types.mjs';
import {prepareAssetUpload} from '../src/asset-upload.mjs';
import {compileProject,discoverAssets} from '../src/compiler.mjs';
import {pack} from '../src/pack.mjs';
import {projectStore} from '../src/project-store.mjs';
import {fileHistory} from '../src/file-history.mjs';
import {compileShader} from '../src/shader-assets.mjs';
import {compileShaderGraph} from '../src/compile-shader-graph.mjs';
import {shaderNodes,shaderTemplates,starterShader} from '../src/shader-graph.mjs';
import {shaderPalette} from '../ui/shader-palette.js';
import {runShaderPipeline} from '../ui/shader-pipeline.js';
import {shaderPresets} from '../src/shader-presets.mjs';
import {compileScript} from '../src/script.mjs';
import {parseScript,formatScript} from '../src/wafflescript.mjs';
import {Runtime,initSync,room_gradient_pixels,room_gradient_region,weather_segments} from '../web-built/runtime/runtime.js';

const temporary=await mkdtemp(join(tmpdir(),'waffle-shaders-'));
try{
  await cp('demo',temporary,{recursive:true});
  const store=await projectStore(temporary);
  const project=JSON.parse(await store.read('project.json','utf8'));
  for(const tile of Object.values(project.tiles))tile.collider='box';
  const bytes=await readFile('src/shaders/presets.spv');
  const definition=await compileShader(bytes);
  assert.equal(definition.uniformSize,64);
  for(const [name,offset] of [['room_origin',48],['room_resolution',56]])
    assert.deepEqual(definition.parameters.find(parameter=>parameter.name===name),
      {name,offset,kind:'float',lanes:2,automatic:name});
  assert.deepEqual(definition.parameters.find(parameter=>parameter.name==='tint'),
    {name:'tint',offset:32,kind:'float',lanes:3});
  assert.match(definition.wgsl,/@fragment/);
  assert.match(definition.msl,/fragment /);
  await assert.rejects(compileShader(bytes.subarray(0,18)),/SPIR-V binary/);
  assert.deepEqual(shaderPalette.map(({kind})=>kind).sort(),Object.keys(shaderNodes).sort());
  assert.ok(shaderPalette.every(({description})=>description.length>0));
  for(const kind of Object.keys(shaderTemplates)){
    const graph=starterShader(kind), result=await compileShaderGraph(graph);
    assert.match(result.wgsl,/@fragment/,kind);
    assert.match(result.msl,/fragment /,kind);
    assert.ok(result.spirv.length>20,kind);
  }
  assert.equal((await compileShaderGraph(starterShader('mist'))).parameters.find(parameter=>parameter.name==='mist_color').color,true);
  const graph=starterShader('crt');
  const first=await compileShaderGraph(graph);
  graph.nodes.find(node=>node.name==='strength').value=.5;
  const changed=await compileShaderGraph(graph);
  assert.equal(changed.fingerprint,first.fingerprint,'Uniform defaults reuse the compiled shader');
  assert.deepEqual(changed.parameters.find(parameter=>parameter.name==='strength').defaults,[.5]);
  const loop=starterShader('crt');
  loop.nodes.at(-1).inputs[0]=loop.output;
  await assert.rejects(compileShaderGraph(loop),/creates a loop/);
  const invalid=starterShader('empty');
  invalid.nodes[0].inputs=['n2'];
  invalid.nodes.push({id:'n2',kind:'time',inputs:[]});
  await assert.rejects(compileShaderGraph(invalid),/UV needs vector/);

  const upload=await prepareAssetUpload(project,store,{
    filename:'tint.spv',kind:'shader',name:'My Shader!',tags:['test','screen','test'],data:bytes,
  });
  assert.equal(upload.path,'assets/shaders/my-shader.spv');
  const history=fileHistory(store);
  const edit=await history.saveMany(upload.pending,()=>store.save([...upload.pending]));
  const restore=async(_,__,save,source)=>{
    await compileProject(temporary,{store:source});
    await save();
  };
  await history.restore(edit,true,restore);
  assert.ok(!(await discoverAssets(temporary,store)).includes(upload.path));
  assert.ok(!JSON.parse(await store.read('project.json','utf8')).shaders?.my_shader);
  await history.restore(edit,false,restore);
  const [asset]=assetCatalog(project,await discoverAssets(temporary,store)).filter(item=>item.kind==='shader');
  assert.equal(asset.name,'My Shader!');
  assert.deepEqual(asset.tags,['test','screen']);

  const game=parseScript(`on game startup
  apply_shaders
    shader("preset:scanlines", strength: 40)
    shader("my_shader", strength: 15, tint: [1.0, 0.5, 0.25])
  end
end
`);
  const room=parseScript(`on init
  apply_shaders
    shader("my_shader", strength: 75, tint: [0.75, 0.5, 0.25])
    shader("preset:fog")
  end
end
`);
  assert.deepEqual(parseScript(formatScript(room)),room);
  const scripts=new Map([['game',game],['room:'+project.start,room]]);
  const cart=await compileProject(temporary,{project,scripts,store});
  assert.equal(cart.runtimeAbi,23);
  assert.deepEqual(Object.keys(cart.shaders),['preset:scanlines','my_shader','preset:fog']);
  assert.throws(()=>compileScript(room,{},undefined,{roomScript:false,shaders:cart.shaderDefinitions}),/Room or Game/);
  assert.throws(()=>compileScript(parseScript('on init\n set_room_shader("fog",50)\nend'),{},undefined,{gameScript:true,roomScript:true}),/Room script/);
  assert.throws(()=>compileScript(parseScript('on init\napply_shaders\nshader("my_shader", tint: [1.0, 2.0])\nend\nend'),
    {},undefined,{roomScript:true,shaders:cart.shaderDefinitions}),/Invalid shader parameter tint/);

  initSync({module:await readFile('web-built/runtime/runtime_bg.wasm')});
  {
    const navigation=Object.getOwnPropertyDescriptor(globalThis,'navigator');
    const Path=globalThis.Path2D;
    const strokes=[];
    const ctx={clearRect(){},drawImage(){},save(){},restore(){},stroke(){strokes.push(this.strokeStyle);}};
    const surface={getContext:()=>ctx};
    const owner={ownerDocument:{createElement:()=>surface}};
    Object.defineProperty(globalThis,'navigator',{configurable:true,value:{}});
    globalThis.Path2D=class{moveTo(){}lineTo(){}};
    try{
      const uniforms=new Float32Array(16);
      uniforms[5]=100;
      uniforms[7]=1;
      uniforms[11]=96;
      const rain={shader:'preset:rain',uniforms:[...new Uint32Array(uniforms.buffer)]};
      const result=runShaderPipeline(owner,'room',{width:320,height:180},shaderPresets,[rain],42);
      assert.equal(result.image,surface);
      assert.equal(result.status,undefined);
      assert.ok(strokes.length>0&&strokes.every(color=>color==='rgb(0,0,0)'));
      const mixed=runShaderPipeline(owner,'room',{width:320,height:180},shaderPresets,[rain,{shader:'custom'}],42);
      assert.equal(mixed.image,surface);
      assert.match(mixed.status,/WebGPU/);
    }finally{
      if(navigation)Object.defineProperty(globalThis,'navigator',navigation);
      else delete globalThis.navigator;
      globalThis.Path2D=Path;
    }
  }
  const runtime=Runtime.from_cartridge(pack(cart));
  try{
    const frame=decodeFrame(runtime.step_buttons(0));
    assert.deepEqual(frame.events.filter(event=>event.kind==='script_error'),[]);
    assert.deepEqual(frame.roomSettings.shaderPipeline.map(pass=>pass.shader),['my_shader','preset:fog']);
    assert.deepEqual(frame.gameSettings.postprocessing.map(pass=>pass.shader),['preset:scanlines','my_shader']);
    const roomUniforms=new Float32Array(new Uint32Array(frame.roomSettings.shaderPipeline[0].uniforms).buffer);
    assert.deepEqual([...roomUniforms.slice(8,11)],[.75,.5,.25]);
    const save=runtime.save_game();
    runtime.reset();
    runtime.load_game(save);
    const restored=decodeFrame(runtime.snapshot());
    assert.deepEqual(restored.roomSettings.shaderPipeline,frame.roomSettings.shaderPipeline);
    assert.deepEqual(restored.gameSettings.postprocessing,frame.gameSettings.postprocessing);
  }finally{runtime.free();}

  const windRoom=parseScript(`on init
  set_room_wind(0, 35)
end

on a
  local_real.angle = -90.5
  local_real.strength = 45.5
  set_room_wind(local_real.angle, local_real.strength)
end

on b
  apply_shaders
    shader("preset:wind", direction: local_real.angle, strength: local_real.strength)
  end
end
`);
  assert.deepEqual(parseScript(formatScript(windRoom)),windRoom);
  const windCart=await compileProject(temporary,{project,scripts:new Map([['room:'+project.start,windRoom]]),store});
  assert.equal(windCart.runtimeAbi,33);
  const windy=Runtime.from_cartridge(pack(windCart));
  try{
    const step=buttons=>{
      const frame=decodeFrame(windy.step_buttons(buttons));
      assert.deepEqual(frame.events.filter(event=>event.kind==='script_error'),[]);
      return frame.roomSettings;
    };
    assert.deepEqual(step(0).shader,{kind:'wind',strength:35});
    const steered=step(16);
    assert.equal(steered.windDirection,269.5);
    assert.deepEqual(steered.shader,{kind:'wind',strength:46});
    const save=windy.save_game();
    const [pass]=step(32).shaderPipeline;
    assert.equal(pass.shader,'preset:wind');
    const uniforms=new Float32Array(Uint32Array.from(pass.uniforms).buffer);
    assert.equal(uniforms[5],45.5);
    assert.equal(uniforms[11],-90.5);
    windy.load_game(save);
    assert.equal(decodeFrame(windy.snapshot()).roomSettings.windDirection,269.5);
  }finally{windy.free();}

  const viewport=[0,0,320,180];
  const weatherAt=(kind,direction,strength,tick=42,view=viewport)=>{
    const words=weather_segments(kind,Int32Array.from(view),tick,direction,strength);
    return Array.from({length:words.length/5},(_,i)=>words.subarray(5*i,5*i+5));
  };
  const strong=weatherAt('wind',0,100), rotated=weatherAt('wind',90,100);
  assert.ok(strong.length>weatherAt('wind',0,25).length);
  assert.equal(weatherAt('wind',0,0).length,0);
  assert.ok(strong.every(([x0,,x1])=>x0>x1),'A rightward gust trails to the left');
  assert.ok(rotated.every(([,y0,,y1])=>y0>y1),'A downward gust trails upward');

  const weatherRoom=parseScript(`on init
  set_room_weather("rain", 0, 70)
  apply_background_shaders
    shader("preset:rain")
  end
end

on a
  local_real.angle = 135.5
  set_room_weather("snow", 0 - local_real.angle, 60)
  apply_background_shaders
    shader("preset:rain", direction: local_real.angle)
    shader("preset:snow", direction: 0)
  end
end

on b
  reset_room_shader()
end
`);
  assert.deepEqual(parseScript(formatScript(weatherRoom)),weatherRoom);
  const weatherCart=await compileProject(temporary,{project,scripts:new Map([['room:'+project.start,weatherRoom]]),store});
  assert.equal(weatherCart.runtimeAbi,35);
  for(const name of ['scanlines','grid','ripple','fog','volumetric','rain','snow','wind']){
    const direction=weatherCart.shaderDefinitions['preset:'+name].parameters.find(parameter=>parameter.name==='direction');
    assert.equal(direction.offset,44);
  }
  const weather=Runtime.from_cartridge(pack(weatherCart));
  try{
    const step=buttons=>{
      const frame=decodeFrame(weather.step_buttons(buttons));
      assert.deepEqual(frame.events.filter(event=>event.kind==='script_error'),[]);
      return frame.roomSettings;
    };
    const floats=pass=>new Float32Array(Uint32Array.from(pass.uniforms).buffer);
    const initial=step(0);
    assert.equal(initial.weatherDirection,0);
    assert.deepEqual(initial.shader,{kind:'rain',strength:70});
    assert.equal(floats(initial.backgroundShaders[0])[11],96);
    const steered=step(16);
    assert.equal(steered.weatherDirection,224.5);
    assert.deepEqual(steered.shader,{kind:'snow',strength:60});
    assert.deepEqual(steered.backgroundShaders.map(pass=>floats(pass)[11]),[135.5,0]);
    assert.deepEqual(steered.backgroundShaders.map(pass=>floats(pass)[6]),[1,1],'Explicit 0° is distinct from an older save with no heading');
    const save=weather.save_game();
    assert.equal(step(32).weatherDirection,undefined);
    weather.load_game(save);
    assert.equal(decodeFrame(weather.snapshot()).roomSettings.weatherDirection,224.5);
  }finally{weather.free();}

  for(const kind of ['rain','snow']){
    const horizontal=weatherAt(kind,180,100,0);
    const vertical=weatherAt(kind,90,100,0);
    const next=weatherAt(kind,90,100,1);
    assert.ok(horizontal.length>50&&vertical.length>50);
    assert.equal(weatherAt(kind,0,0).length,0);
    assert.ok(horizontal.every(([x0,y0,x1,y1])=>x0<x1&&y0===y1));
    assert.ok(vertical.every(([x0,y0,x1,y1])=>x0===x1&&y0>y1));
    for(const [x,y] of vertical.filter(([x,y])=>x>8&&x<310&&y>8&&y<170)){
      assert.ok(next.some(([nextX,nextY])=>nextX===x&&nextY>y&&nextY<y+6),'Weather falls in the selected direction');
    }
  }

  for(const kind of ['wind','rain','snow']){
    const visibleInBoth=view=>weatherAt(kind,120,80,500,view)
      .map(([x0,y0,x1,y1,alpha])=>[x0+view[0],y0+view[1],x1+view[0],y1+view[1],alpha])
      .filter(([x0,y0,x1,y1])=>Math.min(x0,x1)>110&&Math.max(x0,x1)<250&&Math.min(y0,y1)>35&&Math.max(y0,y1)<152);
    const first=visibleInBoth(viewport), second=visibleInBoth([95,21,256,160]);
    assert.ok(first.length>0);
    assert.equal(first.length,second.length);
    assert.ok(first.every((stroke,i)=>stroke.every((coordinate,j)=>Math.abs(coordinate-second[i][j])<.0001)),
      kind+' stays in room coordinates as the camera moves and changes size');
  }

  project.shaders.created_shader={title:'Created in Studio',source:'assets/shaders/created_shader.spv',graph};
  const gradientRoom=parseScript(`on init
  set_room_background("#242424")
  set_background_gradient("linear", "smooth")
  set_gradient_axis(0, 0, 1, 0)
  set_gradient_stop(1, 0, "#000000")
  set_gradient_stop(2, 0.5, "#ff0000")
  set_gradient_stop(3, 1, "#ffffff")
  apply_shaders
    shader("created_shader")
  end
end

on b
  set_background_gradient("linear", "dithered")
  set_gradient_palette_color(1, "#000000")
  set_gradient_palette_color(2, "#ffffff")
end

on x
  set_background_gradient("radial", "smooth")
  set_gradient_focus(1, 0.25, 0.5, 0.65, "#f00000")
  set_gradient_focus(2, 0.75, 0.5, 0.65, "#0000f0")
end

on a
  clear_gradient_slot("focus", 2)
end

on menu
  set_background_gradient("none", "smooth")
end
`);
  assert.deepEqual(parseScript(formatScript(gradientRoom)),gradientRoom);
  assert.throws(()=>compileScript(gradientRoom,{},undefined,{roomScript:false}),/room script/);
  const gradientCart=await compileProject(temporary,{project,scripts:new Map([['room:'+project.start,gradientRoom]]),store});
  assert.equal(gradientCart.runtimeAbi,23);
  const gradientRuntime=Runtime.from_cartridge(pack(gradientCart));
  try{
    const step=(input=0)=>{
      const frame=decodeFrame(gradientRuntime.step_buttons(input));
      assert.deepEqual(frame.events.filter(event=>event.kind==='script_error'),[]);
      return frame.roomSettings;
    };
    const draw=settings=>room_gradient_pixels(16,12,JSON.stringify(settings.backgroundGradient),settings.background);
    const drawRegion=(settings,left,top)=>room_gradient_region(16,12,left,top,63,47,
      JSON.stringify(settings.backgroundGradient),settings.background);
    const pixel=(bytes,x,y,width=16)=>Array.from(bytes.slice((y*width+x)*4,(y*width+x)*4+3));
    function checkPan(settings,left,top){
      const first=drawRegion(settings,left,top);
      const second=drawRegion(settings,left+5,top+3);
      const full=room_gradient_pixels(63,47,JSON.stringify(settings.backgroundGradient),settings.background);
      for(let y=0;y<9;y++)for(let x=0;x<11;x++){
        const expected=pixel(full,left+x+5,top+y+3,63);
        assert.deepEqual(pixel(first,x+5,y+3),expected);
        assert.deepEqual(pixel(second,x,y),expected);
      }
    }
    const line=step();
    const lineColors=draw(line);
    assert.ok(pixel(lineColors,7,6)[0]>200);
    assert.ok(pixel(lineColors,7,6)[1]<30);
    assert.ok(pixel(lineColors,15,6)[1]>200);
    const pass=line.shaderPipeline[0], bytes=new Float32Array(new Uint32Array(pass.uniforms).buffer);
    assert.equal(bytes[changed.parameters.find(p=>p.name==='strength').offset/4],.5);
    const dither=step(32), pixels=draw(dither);
    assert.ok(dither.backgroundGradient.dithered);
    for(let i=0;i<pixels.length;i+=4){
      assert.ok([0,255].includes(pixels[i]));
      assert.equal(pixels[i],pixels[i+1]);
      assert.equal(pixels[i],pixels[i+2]);
    }
    assert.notDeepEqual([...new Set(pixels.slice(0,16*4).filter((_,index)=>index%4===0))],[0]);
    checkPan(dither,-3,5);
    const radial=step(64), radialColors=draw(radial);
    assert.ok(pixel(radialColors,4,6)[0]>200);
    assert.ok(pixel(radialColors,12,6)[2]>200);
    checkPan(radial,7,5);
    const checkpoint=gradientRuntime.save_game();
    assert.equal(step(16).backgroundGradient.foci[1],null);
    gradientRuntime.load_game(checkpoint);
    assert.deepEqual(decodeFrame(gradientRuntime.snapshot()).roomSettings.backgroundGradient,radial.backgroundGradient);
    assert.equal(step(128)?.backgroundGradient,undefined);
  }finally{gradientRuntime.free();}
  const layerProject={...project,start:'sky',sprites:{moon:{source:'assets/sprites/key.png'},
    portrait:{source:'assets/sprites/maker.aseprite'}},rooms:{sky:{cols:20,rows:12},cellar:{cols:20,rows:12}}};
  const layerGame=parseScript(`on game startup
  init_properties
    draw_hud_sprite("badge", "portrait", "bottom_right", 4, 6, 2)
  end
  flag.always = math.random_chance(100)
  flag.never = math.random_chance(0)
  global.sign = math.random_sign()
end`);
  const sky=parseScript(`on init
  init_properties
    draw_background_sprite("moon", "moon", 30, 20, 0.25)
    apply_background_shaders
      shader("my_shader")
    end
  end
end
on a
  room("cellar")
end`);
  const cellar=parseScript('on b\n hide("badge")\nend');
  assert.deepEqual(parseScript(formatScript(sky)),sky);
  const misplaced=parseScript('on game startup\n apply_background_shaders\n  shader("my_shader")\n end\nend');
  assert.throws(()=>compileScript(misplaced,{},undefined,{gameScript:true,roomScript:true,shaders:cart.shaderDefinitions}),/Room script/);
  const layers=await compileProject(temporary,{project:layerProject,scripts:new Map([['game',layerGame],['room:sky',sky],['room:cellar',cellar]]),store});
  assert.equal(layers.runtimeAbi,21);
  assert.ok(layers.atlases.sky.entries['sprite/moon/0']);
  assert.equal(layers.atlases.cellar.entries['sprite/moon/0'],undefined);
  for(const atlas of Object.values(layers.atlases))assert.ok(atlas.entries['sprite/portrait/0']);
  const layerRuntime=Runtime.from_cartridge(pack(layers));
  try{
    const step=input=>{
      const frame=decodeFrame(layerRuntime.step_buttons(input));
      assert.deepEqual(frame.events.filter(event=>event.kind==='script_error'),[]);
      return frame;
    };
    const frame=step(0);
    assert.deepEqual(frame.backgroundSprites.moon,{image:'sprite/moon/0',anchor:'top_left',offset:[30,20],scale:1,parallax:.25});
    assert.equal(frame.hudSprites.badge.anchor,'bottom_right');
    assert.equal(frame.hudSprites.badge.scale,2);
    assert.equal(frame.roomSettings.backgroundShaders[0].shader,'my_shader');
    assert.equal(frame.roomSettings.shaderPipeline,undefined);
    assert.equal(frame.actors.length,0);
    const save=layerRuntime.save_game();
    const {decodeSave}=await import('../src/save.mjs');
    assert.deepEqual(decodeSave(save).flags,['always']);
    assert.ok([-1,1].includes(Number(decodeSave(save).globals.sign)));
    const next=step(16);
    assert.equal(next.room,'cellar');
    assert.ok(next.hudSprites.badge);
    assert.equal(next.backgroundSprites,undefined);
    assert.equal(next.roomSettings?.backgroundShaders,undefined);
    assert.equal(step(32).hudSprites,undefined);
    layerRuntime.load_game(save);
    assert.deepEqual(decodeFrame(layerRuntime.snapshot()).backgroundSprites,frame.backgroundSprites);
    assert.deepEqual(decodeFrame(layerRuntime.snapshot()).hudSprites,frame.hudSprites);
  }finally{layerRuntime.free();}
  console.log('Passed persistent HUD sprites, room-local background sprites and shaders, and random reporters');
  console.log('Passed shader upload and graph compilation, pipeline scope and uniform defaults, gradient rendering and save restoration');
}finally{await rm(temporary,{recursive:true,force:true});}
