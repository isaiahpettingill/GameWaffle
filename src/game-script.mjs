import {gameScriptPath,legacyScriptPath,readScriptFile} from './script-source.mjs';
import {formatScript} from './wafflescript.mjs';

export function initialGameScript(project,{examples=false}={}){
  const camera=project.camera??{};
  const display=camera.resolution
    ? {op:'set_display_resolution',width:camera.resolution[0],height:camera.resolution[1]}
    : {op:'set_adaptive_display',min_width:camera.min_width??128,min_height:camera.min_height??128,
      max_width:camera.max_width??512,max_height:camera.max_height??512,zoom:camera.zoom??2};
  const startup=[display,{op:'set_default_camera',target:camera.groupCamera?'group':'player'},
    {op:'set_minimap',mode:project.minimap??'off'},{op:'set_first_controller',player:2}];
  if(project.physicsModel==='collider')startup.push({op:'set_air_drag',drag:{real:0.1}});
  return {
    events:{init:[],game_startup:[{op:'init_properties',body:startup}]},
    declarations:{globals:{...(examples?{score:0}:{}),...project.variables},
      flags:{...(examples?{level_complete:false}:{}),...project.flags},
      events:{...(examples?{level_finished:'Level finished'}:{}),...project.events},
      controls:{...project.controls},menus:{...project.menus}},
    ...(examples?{
      constants:{starting_lives:3},
      collections:{types:{item:{amount:{type:'integer',default:1}}},inventories:{backpack:['item']},arrays:{scores:'integer'}},
    }:{}),
  };
}

export const readGameScriptFile=(project,read)=>readScriptFile(read,project.gameScript??gameScriptPath,
  project.gameScript?undefined:legacyScriptPath(gameScriptPath));

export async function readGameScript(project,read){
  const {unit}=await readGameScriptFile(project,read);
  return unit?inheritGameDeclarations(project,unit):null;
}

export function inheritGameDeclarations(project,unit){
  const inherited=Object.fromEntries(['controls','menus']
    .filter(key=>unit.declarations?.[key]==null&&Object.keys(project[key]??{}).length)
    .map(key=>[key,project[key]]));
  if(!Object.keys(inherited).length)return unit;
  unit.declarations={...unit.declarations,...inherited};
  if(unit.source!=null)unit.source=formatScript({declarations:inherited})+'\n'+unit.source;
  return unit;
}
