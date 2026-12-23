import {recursiveRoutines} from '../src/v3/source.mjs';
import {registerShaderBlocks, encodeShaderPipeline, decodeShaderPipeline} from './shader-blocks.js';
import * as Blockly from 'blockly/core';
import * as English from 'blockly/msg/en';
import './block-picker.js';
import {installBlockSelection} from './block-selection.js';
import {wheelPixels} from './pixel-display.js';
import {branchBody,branchCondition} from './conditional-block.js';
import {matchArmBody,matchArmPattern} from './match-block.js';
import {formatMatchPatterns,formatScript,parseMatchPatterns,parseScript} from '../src/wafflescript.mjs';
import { Events, Blocks, buttons, controlTransfers, inputEvent, receivedEvent, timerEvent, controllerEvent, messageInputs, entityQueries, entityGroups, reporters, gradientCommands, tileCommands, drawingCommands, collectionCommands, commandScopeError, valueInput } from '../src/schema.mjs';
import {roomShaders} from '../src/room-shaders.mjs';
import {physicsArgumentDefault} from '../src/physics-units.mjs';
import {initScope,initialEnumOptions,initialFieldsFor,instanceFields,layerFields,physicsModes} from '../src/init-properties.mjs';
import { conditionalBranches, constantType, globalScopes, parseParameters, routineNameError, scriptNameError, staticScope, variableName } from '../src/script.mjs';
import {callArguments, callBlock, definitionBlock, enclosingRoutine, registerRoutineBlocks, routineParameters, routineSignature} from './routine-blocks.js';
import { argumentInput, logicDefinitions, logicStatements, collectionReporterType, collectionReporters, entityBlockName, entityQueryStyle, reporterBlock, reporterBlockType, readValue, slot, numericSlot, queryPicker, referenceSlot, roomReadings } from './logic-blocks.js';

Blockly.setLocale(English);

const groups = {
  events: {name:'Events',color:'#925321',commands:['emit_event','emit_event_with_entity']},
  control: {name:'Control',color:'#925321'},
  input: {name:'Input',color:'#22665b',commands:['set_first_controller','assign_entity_player']},
  operators: {name:'Math & logic',color:'#4d6729'},
  variables: {name:'Variables',color:'#8a472f'},
  routines: {name:'Routines',color:'#773e78'},
  motion: {name:'Motion',color:'#315d99',commands:['velocity','entity_velocity','set_position','move_by','move_entity',
    'force','force_entity','impulse','push_entity','set_entity_friction','apply_gravity','jump_force','jump','walk','chase']},
  entities: {name:'Entities',color:'#337479',commands:['spawn','clone_entity','delete_clone','remove_self','remove_entity','set_entity_visible',
    'set_respawn','respawn_when','set_entity_persistence','set_entity_always_active']},
  combat: {name:'Combat',color:'#933c56',commands:['set_health','damage_entity','heal_entity','damage','fire_projectile',
    'set_entity_team','set_entity_max_health','set_health_bar']},
  tile: {name:'Tiles',color:'#784f89',commands:tileCommands},
  world: {name:'Room',color:'#345d79',commands:['room','start_room_run','use_dungeon_door','set_dungeon_auto_doors','set_room_scroll_speed','set_room_border','set_room_exit','set_room_gravity','set_air_drag','save_game','checkpoint','go_to_last_checkpoint']},
  camera: {name:'Camera',color:'#475d8a',commands:['camera_follow_entity','follow_player','group_camera','follow','camera',
    'camera_zoom','set_camera_bottom_inset','reset_room_camera','set_default_camera','set_split_screen']},
  background: {name:'Background',color:'#665283',commands:['set_room_background','set_room_background_image','set_background_image_transform','draw_background_sprite',...gradientCommands]},
  looks: {name:'Appearance',color:'#6a499c',commands:['animate','animate_once','flip_sprite_x','flip_sprite_y','set_sprite_rotation',
    'rotate_sprite','set_sprite_shadow','set_entity_layer','set_room_depth_sort','burst','burst_at','emit','set_emitter','emit_for','stop_fx']},
  shaders: {name:'Shaders',color:'#805584',commands:['set_room_shader','set_room_weather','reset_room_shader']},
  sound: {name:'Sound',color:'#885268',commands:['sound','stop_sound','set_room_music','set_room_ambience']},
  display: {name:'Display',color:'#345d79',commands:['set_display_resolution','set_adaptive_display']},
  drawing: {name:'Drawing',color:'#594aad',commands:drawingCommands},
  text: {name:'Text & HUD',color:'#5a536d',commands:['set_text_color','draw_text','type_text','draw_hud_sprite','set_hud_font','counter','bar','hide','say','ask','show_menu','set_minimap']},
  collections: {name:'Collections',color:'#725b26',commands:collectionCommands},
};
// Older commands still need styling when existing code is opened or pasted.
const legacyInventory=['show_inventory','use_selected_item','give','take','give_player','take_player','count_player','use_player_item','item_icon'];
const entityFieldTypes={integer:0,real:{real:0},boolean:false,string:''};
const entityFieldCommand='waffle_set_entity_field',entityTagCommand='waffle_edit_entity_tag';
const entityFieldKind=Object.fromEntries(Object.keys(entityFieldTypes).map(kind=>['set_entity_'+kind,kind]));
const entityTagAction={add_component:'Add',remove_component:'Remove'};
const commandStyles = {release_camera:'camera',fire:'combat',break_entity:'combat',retry_checkpoint:'world',set_room_wind:'shaders',instance_property:'events',layer_property:'events',room_exit:'events',alternate_exit:'events',
  dungeon_grid:'events',dungeon_template:'events',scroll_course:'events',scroll_section:'events',
  ...Object.fromEntries(legacyInventory.map(id=>[id,'collections'])),
  ...Object.fromEntries([...Object.keys(entityFieldKind),...Object.keys(entityTagAction)].map(id=>[id,'entities'])),
  ...Object.fromEntries(Object.entries(groups).flatMap(([style,group])=>(group.commands??[]).map(id=>[id,style])))};
const eventLabels = {
  start:'room starts', game_startup:'game starts', use_item:'an item is used', restored:'a save loads', tick:'every tick',
  a:'A is pressed', b:'B is pressed', x:'X is pressed', menu:'Start is pressed',
  begin_contact:'contact begins', end_contact:'contact ends', damage:'I take damage', destroy:'I am destroyed', fall:'I fall off the map', animation_finished:'animation finishes', menu_selected:'a menu closes',
};
const worldEvents = Events.filter(id=>!['init','tick','game_startup','clone_start','fall'].includes(id));
const roomEvents = ['start','restored','menu_selected','use_item',...buttons.slice(4)];
const tileEvents = worldEvents;
const eventBlock = 'waffle_event', worldHat = 'waffle_world_event', roomHat='waffle_room_event', inputHat = 'waffle_input_event', receivedHat='waffle_received_event';
const tileHat='waffle_tile_event',timerHat='waffle_timer',controllerHat='waffle_controller_event';
const legacyResourceDeclaration='waffle_legacy_resource_declaration';
const initConnections=['waffle','waffle_init_properties'];
const conditionShape = new Blockly.zelos.ConstantProvider().SHAPES.HEXAGONAL;
const logic = Object.fromEntries(logicDefinitions(conditionShape).map(spec=>[spec.type,spec]));
const commandType = id => 'waffle_'+id+(messageInputs[id]?'_text':'');

const statementLabels={
  damage:'Attack for %1 damage in a %2 × %3 box',
  fire:'Fire %1 at %2 speed for %3 damage',
  line:'Line from X %1 Y %2\nto X %3 Y %4',
  draw_text:'HUD text %2\nnamed %1 in %3\nat %4 · X %5 Y %6',
  type_text:'Type HUD text %2\nnamed %1 in %3\nat %4 · X %5 Y %6\n%7 characters/sec · typing indicator %8',
  set_room_shader:'Set shader to %1\nat %2% strength',
  set_room_wind:'Set wind direction to %1°\nat %2% strength',
  set_room_weather:'Set %1 toward %2°\nat %3% strength',
  set_health_bar:'Show health bar %1\nfill %2 · background %3',
  push_entity:'Push %1\nwith impulse X %2 Y %3',
  fire_projectile:'Fire %1 toward %2\nat speed %3 with %4 damage',
  add_component:'On %1\nadd tag %2',
  remove_component:'On %1\nremove tag %2',
  damage_entity:'Damage %1\nby %2',
  set_respawn:'Respawn %1\n%2 · delay %3 ticks',
  respawn_when:'Respawn %1\nwhen %2 is %3',
  set_entity_integer:'On %1\nset integer %2 to %3',
  set_entity_real:'On %1\nset real %2 to %3',
  set_entity_boolean:'On %1\nset boolean %2 to %3',
  set_entity_string:'On %1\nset string %2 to %3',
  entity_velocity:'Set velocity of %1\nX %2 Y %3',
  move_entity:'Move %1\nby X %2 Y %3',
};

function blockDefinition(id, messageInput = false) {
  const [message,fields] = Blocks[id];
  return {
    type:messageInput?commandType(id):'waffle_'+id, message0:statementLabels[id]??message, style:commandStyles[id],
    ...(id==='set_air_drag'?{tooltip:'Damping per second on dynamic bodies in air. Use 0 to turn it off. In the Game script this sets the default for rooms.'}:{}),
    args0:fields.map(([name,type,fallback,optional])=>{
      if(name==='name'&&(id==='instance_property'||id==='layer_property'))
        return {type:'field_dropdown',name,options:Object.entries(id==='instance_property'?instanceFields:layerFields).map(([key,[label]])=>[label,key])};
      if (valueInput(type) || (messageInput && name===messageInputs[id]))
        return {type:'input_value',name,check:optional?['WaffleValue','WaffleNone']:'WaffleValue'};
      if (Array.isArray(type))
        return {type:'field_dropdown',name,options:type.map(value=>[(name==='shader'?roomShaders[value]??'None':value.replaceAll('_',' ')),value])};
      return {type:'field_input',name,text:fallback};
    }),
    inputsInline:true,previousStatement:'waffle',nextStatement:'waffle',
  };
}
const eventDefinition = (type,events) => ({
  type,message0:'When %1',args0:[{type:'field_dropdown',name:'event',options:events.map(id=>[eventLabels[id],id])}],
  nextStatement:'waffle',style:'events',
});
Blockly.defineBlocksWithJsonArray([
  eventDefinition(eventBlock,Events),
  eventDefinition(worldHat,worldEvents),
  eventDefinition(roomHat,roomEvents),
  eventDefinition(tileHat,tileEvents),
  {type:controllerHat,message0:'When player %1 %2',nextStatement:'waffle',style:'input',args0:[
    {type:'field_dropdown',name:'player',options:['2','1','3','4'].map(slot=>[slot,slot])},
    {type:'field_dropdown',name:'edge',options:[['connects','controller_connected'],['disconnects','controller_disconnected']]},
  ]},
  {type:timerHat,message0:'%1 %2 seconds',nextStatement:'waffle',style:'events',args0:[
    {type:'field_dropdown',name:'mode',options:[['Every','every'],['After','after']]},
    {type:'field_number',name:'seconds',value:1,min:1/60,max:21600},
  ]},
  ...Object.keys(Blocks).map(id=>blockDefinition(id)),
  ...Object.keys(messageInputs).map(id=>blockDefinition(id,true)),
  ...Object.values(logic).filter(spec=>!['waffle_call','waffle_function_call','waffle_param'].includes(spec.type)),
  {type:'waffle_tick',message0:'On tick',nextStatement:'waffle',style:'events',tooltip:'Run this stack on each simulation tick.'},
  {type:'waffle_fall',message0:'On fall of map',nextStatement:'waffle',style:'events',tooltip:'Run this stack when the sprite falls below the room and there is no room transition below.'},
  {type:'waffle_init',message0:'On init',nextStatement:initConnections,style:'events'},
  {type:'waffle_clone_start',message0:'When cloned',nextStatement:'waffle',style:'events'},
  {type:'waffle_game_startup',message0:'On game startup',nextStatement:initConnections,style:'events'},
  {type:'waffle_init_body',message0:'Initial body: %1',style:'events',previousStatement:'waffle',nextStatement:'waffle',
    tooltip:'The compiler creates the body with this mode.',
    args0:[{type:'field_dropdown',name:'mode',options:physicsModes.map(mode=>[mode.replaceAll('_',' '),mode])}]},
  {type:'waffle_declare',message0:'Declare %1 %2 = %3',style:'variables',args0:[
    {type:'field_dropdown',name:'kind',options:[['global','globals'],['flag','flags'],['event','events'],['constant','constants']]},
    {type:'field_input',name:'name',text:'score'}, {type:'input_value',name:'value',check:'WaffleValue'},
  ]},
  {type:'waffle_const_decl',message0:'Constant %1 = %2',style:'variables',args0:[
    {type:'field_input',name:'name',text:'constant'}, {type:'input_value',name:'value',check:'WaffleValue'},
  ]},
  {type:legacyResourceDeclaration,message0:'Declare text resource %1 = %2',style:'text',args0:[
    {type:'field_input',name:'name',text:'greeting'}, {type:'input_value',name:'value',check:'WaffleValue'},
  ]},
]);
const collectionRoots=new Set(['waffle_object_decl','waffle_inventory_decl','waffle_array_decl','waffle_properties_decl']);
const configRoots=new Set(['waffle_bind_input','waffle_define_menu']);
const collectionScalars=['integer','real','boolean','string'];
const declarationName=text=>({type:'field_input',name:'name',text});
const collectionStack=(name,check)=>({type:'input_statement',name,check});
Blockly.common.defineBlocksWithJsonArray([
  {type:'waffle_type_decl',message0:'Type %1',style:'collections',args0:[{type:'field_input',name:'declaration',text:'enum Mode { Idle, Moving(integer) }'}]},
  {type:'waffle_let',message0:'let %1 = %2',style:'control',args0:[{type:'field_input',name:'name',text:'value'},
    {type:'input_value',name:'value',check:'WaffleValue'}],previousStatement:'waffle',nextStatement:'waffle'},
  {type:'waffle_bind_input',message0:'Input action %1 %2',style:'input',
    args0:[declarationName('jump'),collectionStack('entries','waffle_input_binding')]},
  {type:'waffle_input_binding',message0:'Bind to %1',style:'input',
    args0:[{type:'field_dropdown',name:'button',options:buttons.map(id=>[id==='menu'?'START':id,id])}],
    previousStatement:'waffle_input_binding',nextStatement:'waffle_input_binding'},
  {type:'waffle_define_menu',message0:'Menu %1 · title %2 · %3 %4',style:'text',
    args0:[declarationName('pause'),{type:'field_input',name:'title',text:'Pause'},
      {type:'field_dropdown',name:'layout',options:[['Overlay','overlay'],['Full screen','screen']]},collectionStack('entries','waffle_menu_option')]},
  {type:'waffle_menu_option',message0:'Menu option %1',style:'text',
    args0:[{type:'field_input',name:'label',text:'Resume'}],previousStatement:'waffle_menu_option',nextStatement:'waffle_menu_option'},
  {type:'waffle_object_decl',message0:'Object type %1 %2',style:'collections',
    args0:[declarationName('item'),collectionStack('properties','waffle_property_definition')]},
  {type:'waffle_inventory_decl',message0:'Inventory %1 %2',style:'collections',
    args0:[declarationName('backpack'),collectionStack('allowed','waffle_inventory_type')]},
  {type:'waffle_array_decl',message0:'Array %1 of %2 numbers',style:'collections',args0:[declarationName('scores'),
    {type:'field_dropdown',name:'kind',options:[['integer','integer'],['real','real']]}]},
]);
const registries = new WeakMap();
const buttonLabels = {a:'A',b:'B',x:'X',menu:'Start'};
const tileSideLabels={any:'any side',top:'the top face',bottom:'the bottom face',left:'the left side',right:'the right side'};
function menu(field, values, empty, labels = {}, create) {
  return {type:'field_search_dropdown',name:field,options:()=>{
    const options = values();
    const names=typeof labels==='function'?labels():labels;
    const choices=options.map(value=>[Object.hasOwn(names??{},value)?names[value]:value,value]);
    if(create||!choices.length)choices.push([typeof empty==='function'?empty():empty,'']);
    return choices;
  },create};
}
const eventMenu=data=>menu('event',()=>data.events,'Choose event',()=>data.eventsLabels,
  ()=>data.createEvent&&{label:'New event…',open:data.createEvent});
Blockly.Blocks.waffle_string={init(){
  const data=registry(this),spec=logic.waffle_string;
  this.jsonInit({...spec,args0:spec.args0.map(arg=>({...arg,type:'field_waffle_text',editText:data.editText}))});
}};
Blockly.Blocks.waffle_use={init(){
  const data=registry(this);
  this.jsonInit({message0:'Use module %1',style:'routines',args0:[
    menu('name',()=>data.moduleNames??[],'Choose module'),
  ]});
}};
function registry(block) {
  return registries.get(block.workspace.targetWorkspace??block.workspace)??{items:[],actions:buttons,sprites:[],animations:['default'],keys:[],menus:[],events:[],fonts:[],names:[],components:[],fields:[],rooms:[],tiles:[],sounds:[],flags:[],backgrounds:[]};
}
Blockly.Blocks.waffle_init_properties={init(){
  const scope=initScope(registry(this));
  this.jsonInit({type:'waffle_init_properties',message0:'Init '+scope+' properties %1',style:'events',
    tooltip:'Configure the starting properties for this '+scope+'.',
    args0:[{type:'input_statement',name:'body',check:'waffle'}],
    previousStatement:'waffle_init_properties',nextStatement:'waffle'});
}};
Blockly.Blocks.waffle_init_property={init(){
  const scope=initScope(registry(this));
  this.jsonInit({message0:'Initial %1 =',style:'events',previousStatement:'waffle',nextStatement:'waffle',inputsInline:true,args0:[
      {type:'field_dropdown',name:'name',options:Object.entries(initialFieldsFor(scope)).map(([key,label])=>[label,key])},
    ]});
  this.getField('name').setValidator(name=>{
    this.configureValue(name);
    return name;
  });
  this.configureValue(this.getFieldValue('name'));
},
configureValue(name){
  const options=initialEnumOptions(name);
  if(options){
    this.removeInput('value',true);
    this.removeInput('choice',true);
    this.appendDummyInput('choice').appendField(new Blockly.FieldDropdown(options),'choice');
  }else{
    this.removeInput('choice',true);
    if(!this.getInput('value')){
      const input=this.appendValueInput('value').setCheck('WafflePhysicsLiteral');
      input.connection.setShadowState(slot(1).shadow);
    }
  }
  this.setTooltip(name==='gravity_mode'
    ? 'Room gravity applies automatically. With Script-controlled gravity, use apply_gravity on each tick you want gravity applied.'
    : name==='mass'?'Use a fixed total mass on a Dynamic body. Remove the Density property when you use Fixed mass.'
    : name==='density'?'Mass is density × collider area. For a Dynamic body, choose Density or Fixed mass, not both. On fluids, this sets fluid density.'
    : name==='friction'?'Nonnegative surface friction coefficient. Use 0 for no friction. Values above 1 increase grip.'
    : name==='gravity'?'Multiply room gravity by this amount. Use 1 for normal gravity, 0 for none, or a negative number to reverse it.'
    : name==='scale'?'Multiply the sprite and its collider by this amount. Use 1 for the base size.'
    : 'Set this property before the game starts.');
}};
for(const [name,[style,message0,result,parameters]] of Object.entries(reporters)){
  const type=reporterBlockType(name);
  const tileContact=name.startsWith('tile.');
  Blockly.Blocks[type]={init(){
    const data=registry(this);
    this.jsonInit({type,style,message0,output:'WaffleValue',inputsInline:true,
      ...(result==='boolean'?{outputShape:conditionShape}:{}),
      args0:parameters.map(([kind],index)=>{
        const name=argumentInput(index);
        if(Array.isArray(kind))return {type:'field_dropdown',name,options:kind.map(value=>[
          tileContact&&index===2?tileSideLabels[value]:value.replaceAll('_',' '),value,
        ])};
        if(kind==='tile')return menu(name,()=>data.tiles??[],'Choose tile',()=>data.tileLabels);
        return {type:'input_value',name,check:'WaffleValue'};
      })});
  }};
}
registerRoutineBlocks(registry);
registerShaderBlocks(registry,menu);
Blockly.Blocks[inputHat]={init(){
  const data=registry(this);
  this.jsonInit({type:inputHat,message0:'When %1 is %2',args0:[menu('action',()=>data.actions,'Select action',buttonLabels),{type:'field_dropdown',name:'edge',options:[['pressed','pressed'],['released','released']]}],nextStatement:'waffle',style:'input'});
}};
Blockly.Blocks[receivedHat]={init(){
  const data=registry(this);
  this.jsonInit({type:receivedHat,message0:'When I receive %1',
    args0:[eventMenu(data)],nextStatement:'waffle',style:'events'});
}};
Blockly.Blocks.waffle_constant={init(){
  const data=registry(this);
  const spec=logic.waffle_constant;
  this.jsonInit({...spec,args0:[menu('name',()=>data.constantNames??[],'Add a constant')]});
}};
function collectionChoices(block,data,key,id){
  const local=data.collectionDefinitions;
  const schema=local?{...data.collections,...(data.module?{}:local),types:{...data.collections?.types,...local.types},inventories:{...data.collections?.inventories,...local.inventories}}:data.collections??{};
  const inventories=schema.inventories??{};
  const inventory=block.getFieldValue('inventory')||Object.keys(inventories)[0]||(schema.game?'game':'players');
  if(key==='inventory'){
    const owned=Object.keys(inventories);
    if(['inventory.length','inventory.type'].includes(id))return [...owned,'game','players'];
    const root=key=>schema[key]||Object.keys(data.propertyAliases?.[key]??{}).length;
    return ['inventory_append','inventory_remove'].includes(id)?owned:[...owned,...(root('game')?['game']:[]),...(root('players')?['players']:[])];
  }
  if(key==='array')return Object.keys(schema.arrays??{});
  const types=inventory==='game'?[schema.game]:inventory==='players'?[schema.players]:inventories[inventory]??[];
  if(key==='object_type')return types;
  const mode=['inventory_create_child','inventory_remove_child'].includes(id)?'object':['inventory_set','inventory.get'].includes(id)?'scalar':'all';
  const fields=new Set();
  function walk(type,prefix='',depth=0){
    if(depth>=16||fields.size>=500)return;
    for(const [key,field] of Object.entries(schema.types?.[type]??{})){
      const path=prefix+key,object=Object.hasOwn(schema.types??{},field.type);
      if(mode==='all'||object===(mode==='object'))fields.add(path);
      if(object)walk(field.type,path+'.',depth+1);
    }
  }
  types.forEach(type=>walk(type));
  if(mode!=='object')for(const path of Object.keys(data.propertyAliases?.[inventory]??{}))fields.add(path);
  return [...fields].sort();
}
function collectionField(block,data,key,id){
  return menu(key,()=>collectionChoices(block,data,key,id),{
    inventory:'Choose inventory',array:'Choose array',object_type:'Choose object type',property:'Choose property',
  }[key],{game:'Game properties',players:'Player properties'});
}
const collectionFields=new Set(['inventory','array','object_type','property']);
for(const [name,[message0,operands]] of Object.entries(collectionReporters)){
  const type=collectionReporterType(name);
  Blockly.Blocks[type]={init(){
    const data=registry(this);
    this.jsonInit({type,message0,style:'collections',output:'WaffleValue',inputsInline:true,
      ...(name==='inventory.has'?{outputShape:conditionShape}:{}),
      args0:operands.map(key=>key==='index'?{type:'input_value',name:key,check:'WaffleValue'}:collectionField(this,data,key,name))});
  }};
}
const declarationTypes=data=>Object.keys({...data.collections?.types,...data.collectionDefinitions?.types});
Blockly.Blocks.waffle_object_property={init(){
  const data=registry(this);
  this.jsonInit({type:'waffle_object_property',message0:'Property %1 · %2 · default %3',style:'collections',
    args0:[declarationName('amount'),menu('kind',()=>[...collectionScalars,...declarationTypes(data)],'Choose type'),
      {type:'input_value',name:'default',check:['WaffleValue','WaffleNone']}],
    previousStatement:'waffle_property_definition',nextStatement:'waffle_property_definition'});
}};
Blockly.Blocks.waffle_inventory_type={init(){
  const data=registry(this);
  this.jsonInit({type:'waffle_inventory_type',message0:'Allow %1 objects',style:'collections',
    args0:[menu('kind',()=>declarationTypes(data),'Choose object type')],previousStatement:'waffle_inventory_type',nextStatement:'waffle_inventory_type'});
}};
Blockly.Blocks.waffle_properties_decl={init(){
  const data=registry(this);
  this.jsonInit({type:'waffle_properties_decl',message0:'%1 properties use %2 objects',style:'collections',
    args0:[{type:'field_dropdown',name:'owner',options:[['Game','game'],['Player','players']]},
      menu('kind',()=>declarationTypes(data),'Choose object type')]});
}};
function readCollectionDeclarations(blocks,strict=false){
  const schema={types:Object.create(null),inventories:Object.create(null),arrays:Object.create(null)};
  const add=(group,name,value)=>{
    if(strict&&(!variableName(name)||Object.hasOwn(group,name)))throw Error('Use a unique name for each collection, type, or property');
    if(variableName(name))group[name]=value;
  };
  for(const root of blocks){
    const name=root.getFieldValue('name');
    switch(root.type){
      case 'waffle_object_decl': {
        const properties=Object.create(null);
        for(let field=root.getInputTargetBlock('properties');field;field=field.getNextBlock()){
          const initial=field.getInputTargetBlock('default');
          const value=initial?readValue(initial):null;
          add(properties,field.getFieldValue('name'),{type:field.getFieldValue('kind'),...(value===null?{}:{default:value})});
        }
        add(schema.types,name,properties);break;
      }
      case 'waffle_inventory_decl': {
        const allowed=[];
        for(let field=root.getInputTargetBlock('allowed');field;field=field.getNextBlock())allowed.push(field.getFieldValue('kind'));
        add(schema.inventories,name,allowed);break;
      }
      case 'waffle_array_decl':add(schema.arrays,name,root.getFieldValue('kind'));break;
      case 'waffle_properties_decl':add(schema,root.getFieldValue('owner'),root.getFieldValue('kind'));break;
    }
  }
  return schema;
}
function declarationStack(items){
  return items.reduceRight((next,block)=>({...block,...(next?{next:{block:next}}:{})}),null);
}
function readGameConfiguration(blocks,strict=false){
  const controls=Object.create(null),menus=Object.create(null);
  for(const block of blocks){
    if(!configRoots.has(block.type))continue;
    const name=block.getFieldValue('name'),input=block.type==='waffle_bind_input',target=input?controls:menus;
    if(!variableName(name)||Object.hasOwn(target,name)){
      if(strict)throw Error('Use a unique name for each input action or menu');
      continue;
    }
    const entries=[];
    for(let entry=block.getInputTargetBlock('entries');entry;entry=entry.getNextBlock())
      entries.push(entry.getFieldValue(input?'button':'label'));
    if(strict&&!entries.length)throw Error(input?'Bind the input action to a button':'Add an option to the menu');
    target[name]=input?entries:{title:block.getFieldValue('title'),options:entries,...(block.getFieldValue('layout')==='screen'?{fullScreen:true}:{})};
  }
  return {controls,menus};
}
const dynamicFields = {image:['backgrounds','Choose background'],font:['fonts','HUD font'],event:['events','Choose event'],projectile:['sprites','Choose projectile'],sprite:['sprites','Choose an entity type'],item:['items','Register an item'],tag:['animations','Add an animation'],menu:['menus','Create a menu'],room:['rooms','Choose room'],sound:['sounds','Choose sound'],component:['components','Choose tag'],flag:['flags','Any flag state']};
for(const [id,key,list,empty] of [['instance_property','instance','names','Choose a placed entity'],['layer_property','layer','layerNames','Choose a layer']]){
  Blockly.Blocks['waffle_'+id]={init(){
    const data=registry(this),spec=blockDefinition(id);
    spec.args0[0]=menu(key,()=>data[list]??[],empty);
    this.jsonInit(spec);
  }};
}
for(const [id,[,fields]] of Object.entries(Blocks)){
  if(!fields.some(([key])=>Object.hasOwn(dynamicFields,key)||collectionFields.has(key)))continue;
  Blockly.Blocks['waffle_'+id]={init(){
    const spec=blockDefinition(id),data=registry(this);
    if(id==='spawn'&&data.roomScript)spec.message0='Create instance of %1 at X %2 Y %3';
    fields.forEach(([key,type],i)=>{
      if(key==='event'){spec.args0[i]=eventMenu(data);return;}
      if(collectionFields.has(key)){spec.args0[i]=collectionField(this,data,key,id);return;}
      if(valueInput(type)||!Object.hasOwn(dynamicFields,key))return;
      const [list,empty]=dynamicFields[key];
      const nullable=key==='image'||key==='font'||key==='flag'||(key==='room'&&['room_exit','set_room_exit'].includes(id))||id==='set_room_music'||id==='set_room_ambience';
      spec.args0[i]=menu(key,()=>nullable?['',...data[list]]:data[list],empty,
        nullable?{'':id==='set_room_exit'?'Authored route':key==='font'&&id==='set_hud_font'?'Game default':key==='flag'||key==='font'?empty:'None',...data[list+'Labels']}:data[list+'Labels']??{});
    });
    this.jsonInit(spec);
  }};
}
Blockly.Blocks[entityFieldCommand]={init(){
  this.jsonInit({message0:'On %1\nset %2 field %3 to %4',style:'entities',inputsInline:true,
    previousStatement:'waffle',nextStatement:'waffle',args0:[
      {type:'input_value',name:'entity',check:'WaffleValue'},
      {type:'field_dropdown',name:'kind',options:Object.keys(entityFieldTypes).map(kind=>[kind==='string'?'text':kind,kind])},
      {type:'field_input',name:'field',text:'score'},
      {type:'input_value',name:'value',check:'WaffleValue'},
    ]});
  this.getField('kind').setValidator(kind=>{
    if(kind!==this.getFieldValue('kind'))this.getInput('value').connection.setShadowState(slot(entityFieldTypes[kind]).shadow);
    return kind;
  });
}};
Blockly.Blocks[entityTagCommand]={init(){
  const data=registry(this);
  this.jsonInit({message0:'%1 tag %2 on %3',style:'entities',inputsInline:true,
    previousStatement:'waffle',nextStatement:'waffle',args0:[
      {type:'field_dropdown',name:'operation',options:Object.entries(entityTagAction).map(([op,label])=>[label,op])},
      menu('component',()=>data.components,'Choose tag',()=>data.componentsLabels),
      {type:'input_value',name:'entity',check:'WaffleValue'},
    ]});
}};
for(const [id,field,list,empty] of [
  ['pressed','pressed','actions','Select action'],['released','released','actions','Select action'],
  ['action','action','actions','Select action'],['item','item','items','Register an item'],
  ['item_key','item','items','Register an item'],
  ['instance_ref','value','names','Choose entity'],
  ['component_ref','value','components','Choose tag'],
  ['entity_type_ref','value','sprites','Choose entity type'],
]){
  Blockly.Blocks['waffle_'+id]={init(){
    const data=registry(this),spec=logic[this.type];
    this.jsonInit({...spec,args0:[menu(field,()=>data[list],empty,list==='actions'?buttonLabels:data[list+'Labels']??{})]});
  }};
}
Blockly.Blocks.waffle_localized={init(){
  const data=registry(this),spec=logic.waffle_localized;
  const field=menu('key',()=>data.keys,'Choose resource',{},()=>data.createResource&&{label:'+ Add resource…',open:data.createResource});
  field.edit=key=>data.editResource&&data.keys.includes(key)?{label:'Edit resource…',open:()=>data.editResource(key)}:null;
  field.resourcePreview=key=>data.resourceText?.[key];
  this.jsonInit({...spec,args0:[field]});
}};
const variableBlocks=new Set(['waffle_set','waffle_change','waffle_get']);
const privateScope=scope=>scope.startsWith('local')||staticScope(scope);
for(const type of variableBlocks){
  Blockly.Blocks[type]={init(){
    const spec=logic[this.type], data=registry(this);
    const scope=()=>this.getFieldValue('scope')??'global';
    const args0=spec.args0.map(arg=>{
      if(arg.name==='name'){
        const field=menu('name',
        ()=>data.variableChoices?.(scope())??[],
        ()=>scope()==='flag'?'Choose flag':'Choose field',
        ()=>scope().startsWith('local')?data.fieldsLabels:data.variableLabels?.[scope()],
        ()=>{
          const selected=scope();
          if(!data.createField||data.gameScript&&!privateScope(selected))return;
          const kind=selected==='flag'?'flag':selected.startsWith('global')?'variable':'field';
          return {label:'New '+kind+'…',open:(name,select)=>data.createField(selected,name,data.variableChoices(selected),select)};
        });
        field.allowValue=value=>privateScope(scope())&&typeof value==='string'&&!scriptNameError(value);
        field.edit=name=>{
          const selected=scope();
          if(!data.renameField||!privateScope(selected)||!name||scriptNameError(name)||this.isInFlyout)return;
          return {label:'Rename field…',open:()=>data.renameField(selected,name,this)};
        };
        return field;
      }
      const localLabel=data.module?'caller':data.gameScript?'game actor':data.tileScript?'tile':data.roomScript?'room':null;
      if(arg.name==='scope')return {...arg,options:arg.options.map(([label,value])=>[
        localLabel&&value.startsWith('local')?label.replace(/^entity /,localLabel+' '):
          data.module&&staticScope(value)?label.replace(/^script /,'module '):label,value])};
      return arg;
    });
    this.jsonInit({...spec,args0});
  }};
}
const playerShadow=n=>({type:'waffle_player',fields:{value:String(n)}});
const theme = Blockly.Theme.defineTheme('gamewaffle',{
  name:'gamewaffle',base:Blockly.Themes.Classic,
  blockStyles:Object.fromEntries(Object.entries(groups).map(([style,{color}])=>[style,{
    colourPrimary:color,...(['events','input'].includes(style)?{hat:'cap'}:{}),
  }])),
  componentStyles:{
    workspaceBackgroundColour:'#1e1e2e',toolboxBackgroundColour:'#181825',toolboxForegroundColour:'#e0e3f0',
    flyoutBackgroundColour:'#303044',flyoutForegroundColour:'#e0e3f0',flyoutOpacity:.99,
    insertionMarkerColour:'#fff3cc',scrollbarColour:'#737087',cursorColour:'#f4c77e',
  },
  fontStyle:{family:'system-ui, sans-serif',weight:'600',size:12},
});
const block = (id, fields, values, inputSlot=slot) => ({
  kind:'block',type:'waffle_'+id,fields,
  ...(values?{inputs:Object.fromEntries(Object.entries(values).map(([name,value])=>[name,inputSlot(value)]))}:{}),
});
const namedEntitySlot=()=>({shadow:{type:'waffle_entity_find',inputs:{arg0:referenceSlot('instance_ref')}}});
const groupPicker={of_type:'entity_type_ref',with_tag:'component_ref'};
const reporterChoices=(group,namedEntity=false)=>Object.entries(reporters).filter(([,spec])=>spec[0]===group)
  .map(([name,[,,,params]])=>({
    kind:'block',...reporterBlock(name,params.map(([kind,value])=>kind==='tile'?undefined:value),
      (type,value)=>type==='entity'&&namedEntity?namedEntitySlot():(type==='numeric'?numericSlot:slot)(value)),
  }));
const entityChoices=(style,hasTileContext)=>Object.entries(entityQueries)
  .filter(([id])=>id!=='is_player'&&entityQueryStyle(id)===style&&(id!=='on_tile_top'||hasTileContext))
  .map(([id,[,,params]])=>({
    ...block(entityBlockName(id)),
    fields:Object.fromEntries(params.flatMap(([type,value],index)=>Array.isArray(type)?[[argumentInput(index),value]]:[])),
    inputs:Object.fromEntries(params.flatMap(([type,value],index)=>{
      if(Array.isArray(type))return [];
      const picker=queryPicker(id,index);
      return [[argumentInput(index),picker?referenceSlot(picker,picker==='entity_field_ref'?value:undefined)
        :id==='controller_connected'?{shadow:playerShadow(value)}:type==='integer'?namedEntitySlot():slot(value)]];
    })),
  }));
const colorSlot=value=>({shadow:{type:'waffle_color',fields:{value}}});
const colorInput=(id,key)=>key==='color'||id==='set_health_bar'&&['fill','track'].includes(key);
const commands = (style,scope,pixelUnits) => (groups[style].commands??[])
  .filter(id=>!scope||!commandScopeError(id,scope))
  .map(id=>({
  kind:'block',type:commandType(id),
  fields:Object.fromEntries(Blocks[id][1].filter(([,type])=>Array.isArray(type)).map(([key,,fallback])=>[key,fallback])),
  inputs:Object.fromEntries(Blocks[id][1].filter(([name,type])=>valueInput(type)||name===messageInputs[id])
    .map(([key,type,value,optional])=>[key,key==='entity'?value?.actor==='id'&&!scope?.roomScript&&!scope?.gameScript?slot(value):namedEntitySlot()
      :id==='follow_player'?{shadow:playerShadow(value)}
      :colorInput(id,key)?colorSlot(value):(type==='number'?numericSlot:slot)(optional&&id!=='set_room_exit'?null:physicsArgumentDefault(id,key,value,pixelUnits))])),
}));
const category = (style,contents) => ({kind:'category',name:groups[style].name,colour:groups[style].color,contents});
const toolbox = (isRoom,isGame=false,isTile=false,isModule=false,pixelUnits=false,moduleClassName='') => {
  const scope=isModule?null:{roomScript:isRoom,gameScript:isGame,tileScript:isTile};
  const init=hat=>({...block(hat),next:{block:{type:'waffle_init_properties'}}});
  const choices={
    events:[...(isModule?[]:[...(isGame?[init('game_startup'),block('declare',{kind:'events',name:'started'},{value:'Started'})]:[]),
      init('init'),block('init_properties'),block('set_text_color',null,{color:'#ffffff'},colorSlot),
      ...(!isRoom&&!isGame?[block('init_body',{mode:'static'}),block('init_property',{name:'density'},{value:1})]:[]),
      ...(!isRoom&&!isGame&&!isTile?[block('init_property',{name:'scale'},{value:1})]:[]),
      ...(isGame?[block('init_property',{name:'default_font'},{value:'builtin'}),block('init_property',{name:'startup_menu'},{value:'title'})]:[]),
      ...(isRoom&&!isGame?[block('init_property',{name:'room_view',choice:'platformer'}),
        block('instance_property',{name:'layer'},{value:0}),block('layer_property',{name:'collidable'},{value:true}),
        block('room_exit',{edge:'right',routing:'fixed'},{when:true,seamless:false}),block('alternate_exit',{edge:'right'}),
        block('dungeon_grid',null,{columns:3,rows:3,branches:true}),block('dungeon_template',null,{weight:1,rotations:1}),
        block('scroll_course',{direction:'right'},{speed:36}),block('scroll_section')]:[]),
      block('tick'),block('timer'),block('received_event'),
      block(isTile?'tile_event':isRoom?'room_event':'world_event',{event:isTile?'begin_contact':'start'}),
      ...(!isRoom&&!isGame&&!isTile?[block('fall'),block('clone_start')]:[])]),block('event_sender'),block('event_entity')],
    control:[{...block('if',null,{condition:false}),extraState:{otherwise:false}},block('match'),block('let',null,{value:0}),block('param',{name:'value'}),
      block('for_range',{name:'i'},{first:1,last:10,step:1}),block('repeat',null,{times:5}),block('while',null,{condition:false}),block('wait_seconds',null,{seconds:1}),block('wait',null,{ticks:1}),
      ...controlTransfers.map(id=>block(id))],
    input:[...(isGame?[block('bind_input'),block('input_binding'),block('controller_event')]:[]),
      ...(!isModule?[block('input_event',{action:'a',edge:'pressed'})]:[]),
      block('action',{action:'a'}),block('pressed',{pressed:'a'}),block('released',{released:'a'}),block('button',{button:'a'})],
    operators:[block('whole'),block('real'),block('bool'),block('arithmetic',{operation:'add'},{left:4,right:2},numericSlot),
      block('negate',null,{left:5},numericSlot),
      block('compare',{operation:'equal'},{left:0,right:0},numericSlot),
      block('boolean_op',{operation:'and'},{left:false,right:false}),block('not',null,{left:false}),
      block('math_unary',{operation:'sin'},{left:{real:45}}),block('math_binary',{operation:'pow'},{left:{real:2},right:{real:2}}),
      block('arithmetic',{operation:'integer_divide'},{left:5,right:2},numericSlot),
      block('arithmetic',{operation:'bit_and'},{left:3,right:1},numericSlot),block('bit_not',null,{left:0},numericSlot),
      block('conversion',{operation:'to_real'},{left:0},numericSlot),block('none')],
    motion:isRoom?[]:[block('grounded')],
    combat:isRoom||isGame?[]:[block(isTile?'tile_event':'world_event',{event:'damage'}),block('damage_amount')],
    entities:[{kind:'block',type:'waffle_entity_is_player',inputs:{arg0:namedEntitySlot()}},
      ...entityGroups.map(by=>({...block('for_entity_'+by),inputs:{match:by==='clones_of'?namedEntitySlot():referenceSlot(groupPicker[by])}})),
      block('for_entity_players'),
      block('selected_entity'),
      {kind:'block',type:entityFieldCommand,inputs:{entity:namedEntitySlot(),value:slot(0)}},
      {kind:'block',type:entityTagCommand,inputs:{entity:namedEntitySlot()}},
      ...(!isRoom?[block('self'),block('actor',{actor:'x'}),block('actor_real',{actor:'x_real'}),
      block('actor_condition',{actor:'moving'}),block('for_contact'),block('contact_entity')]:[]),...(!isTile?[block('last_clone')]:[])],
    shaders:isRoom||isModule?[block('apply_shaders'),...(!isGame?[block('apply_background_shaders')]:[]),block('shader_pass')]:[],
    text:[...(isGame?[block('define_menu'),block('menu_option')]:[]),
      ...(isRoom?[block('room_reading',{actor:'answer'})]:[]),block('localized',{key:''}),block('string')],
    collections:[block('type_decl'),block('variant'),...(moduleClassName?[block('object_decl',{name:moduleClassName}),block('object_property',null,{default:null})]:[]),...(isGame?[block('object_decl'),block('object_property',null,{default:null}),block('inventory_decl'),
      block('inventory_type'),block('array_decl'),block('properties_decl')]:[]),
      ...Object.entries(collectionReporters).map(([name,[,keys]])=>({
        kind:'block',type:collectionReporterType(name),inputs:keys.includes('index')?{index:slot(1)}:{},
      }))],
  };
  const custom={variables:'WAFFLE_VARIABLES',routines:'WAFFLE_ROUTINES'};
  const startersFirst=['events','input','entities','combat','shaders'];
  return Object.keys(groups).flatMap(style=>{
    if(custom[style])return [{...category(style,[]),custom:custom[style]}];
    const blocks=choices[style]??[], statements=commands(style,scope,pixelUnits);
    const contents=[...(startersFirst.includes(style)?[...blocks,...statements]:[...statements,...blocks]),...entityChoices(style,isTile||isModule),
      ...reporterChoices(style,isRoom||isTile)];
    if(!contents.length)return [];
    const entry=category(style,contents);
    if(style==='shaders'&&!isModule)entry.name=isGame?'Display shaders':'Room shaders';
    return [entry];
  });
};

export const blockCategories=(isRoom,isGame,isTile,isModule)=>toolbox(isRoom,isGame,isTile,isModule).map(category=>category.name);

export function nextConstantName(names){
  const used=new Set(names);
  let name='constant';
  for(let suffix=2;used.has(name);suffix++)name='constant_'+suffix;
  return name;
}

function variableDefault(scope,value) {
  if(scope.endsWith('_real'))return {real:value};
  if(scope.endsWith('_string'))return '';
  if(scope==='flag'||scope.endsWith('_bool'))return false;
  return value;
}

const preferredRowWidth=620;
class WrappingRenderInfo extends Blockly.zelos.RenderInfo {
  shouldStartNewRow_(input,previous){
    if(super.shouldStartNewRow_(input,previous))return true;
    const row=this.inputRows.at(-1);
    if(!this.isInline||!row.hasInlineInput||!input.connection)return false;
    const {MEDIUM_PADDING:spacing,EMPTY_INLINE_INPUT_PADDING:empty}=this.constants_;
    const used=row.elements.reduce((width,element)=>width+element.width+spacing,0);
    const labels=input.fieldRow.reduce((width,field)=>width+(field.isVisible()?field.getSize().width+spacing:0),0);
    const child=input.connection.targetBlock();
    const valueWidth=child?.getHeightWidth().width??empty;
    return used+labels+valueWidth+spacing*2>preferredRowWidth;
  }
}

class WrappingRenderer extends Blockly.zelos.Renderer {
  makeRenderInfo_(block){
    return new WrappingRenderInfo(this,block);
  }
}

Blockly.blockRendering.register('gamewaffle',WrappingRenderer);

class ResponsiveFlyout extends Blockly.VerticalFlyout {
  getFlyoutScale(){
    const width=this.targetWorkspace.getMetricsManager().getViewMetrics().width;
    if(width<=0)return .72;
    const longest=this.getContents().reduce((max,item)=>
      Math.max(max,item.getElement().getBoundingRectangle().getWidth()),0);
    // Leave part of the canvas exposed as a place to drag blocks out of the palette.
    const canvasSpace=Math.min(180,Math.max(26,width*(width<460?.13:.24)));
    const flyoutSpace=width-canvasSpace-Blockly.Scrollbar.scrollbarThickness;
    const contentWidth=longest+this.MARGIN*1.5+this.tabWidth_;
    return Math.min(.72,Math.max(.05,flyoutSpace/contentWidth));
  }

  position(){
    super.position();
    if(!this.isVisible()||!this.svgGroup_)return;
    // Keep the canvas below short categories available for editing and dropping blocks.
    const bottom=this.getContents().reduce((max,item)=>
      Math.max(max,item.getElement().getBoundingRectangle().bottom),0);
    const blank=Math.max(0,this.getHeight()-Math.ceil((bottom+this.MARGIN)*this.getWorkspace().scale));
    this.svgGroup_.style.clipPath=blank>0?`inset(0 0 ${blank}px 0 round 0 6px 6px 0)`:'';
  }
}

Blockly.registry.register(Blockly.registry.Type.FLYOUTS_VERTICAL_TOOLBOX,'responsive',ResponsiveFlyout);

export function mountBlocks(node, onChange, sprites, items, actions, animations, keys, menus, references, onToolboxChange, onEditRoutine, onImports, isRoom=false, createEvent, createField, isGame=false, isTile=false, openFieldRename, editText) {
  const workspace = Blockly.inject(node,{
    theme, renderer:'gamewaffle', trashcan:true, media:'./blockly-media/',
    grid:{spacing:24,length:1,colour:'#4a485c',snap:false},
    move:{scrollbars:{horizontal:true,vertical:true},drag:true,wheel:true},
    zoom:{controls:true,wheel:false,startScale:.75,minScale:.16,maxScale:1.6,scaleSpeed:1.15},
    plugins:{flyoutsVerticalToolbox:'responsive'},
    toolbox:{kind:'categoryToolbox',contents:toolbox(isRoom,isGame,isTile,false,references.pixelUnits)},
  });
  // Blockly's workspace menu and cleanup shortcut both call this method.
  workspace.cleanUp=autoFormat;
  const data={sprites,items,actions,animations:[...animations],keys,menus,...references,roomScript:isRoom,gameScript:isGame,tileScript:isTile,createEvent,createField,editText};
  registries.set(workspace,data);
  const blockSelection=installBlockSelection(node,workspace);
  let constants={};
  let importsDuringLoad;
  const encodeValue=(value,fallback)=>slot(value,fallback,importsDuringLoad);
  let externalRoutines={},loadingRoutines=null,previousImports='';
  function declarations(){
    return workspace.getTopBlocks(false).filter(definitionBlock);
  }
  function signatures(isFunction){
    const entries=new Map();
    for(const [name,routine] of Object.entries(loadingRoutines??{})){
      if(Boolean(routine.returnType||!routine.body)===isFunction)entries.set(name,routineParameters(routine));
    }
    for(const declaration of declarations()){
      if((declaration.type==='waffle_fn')===isFunction){
        const name=declaration.getFieldValue('name');
        if(!entries.has(name))entries.set(name,declaration.parameters);
      }
    }
    for(const [module,unit] of Object.entries(externalRoutines)){
      if(!workspace.getTopBlocks(false).some(block=>block.type==='waffle_use'&&block.getFieldValue('name')===module)&&!loadingRoutines)continue;
      for(const [name,routine] of Object.entries(unit.routines??{})){
        if(Boolean(routine.returnType||!routine.body)===isFunction)entries.set(module+'.'+name,routineParameters(routine));
      }
    }
    return entries;
  }
  data.routineNames=isFunction=>[...signatures(isFunction).keys()];
  data.signature=(name,isFunction)=>signatures(isFunction).get(name);
  data.editRoutine=block=>onEditRoutine({
    id:block.id,name:block.getFieldValue('name'),parameters:block.parameters.map(param=>({...param})),isFunction:block.type==='waffle_fn',
  });

  function routineCall(kind,name,args=[]){
    const isFunction=kind==='waffle_function_call';
    const parameters=data.signature(name,isFunction)??args.map((_,index)=>({name:'Argument '+(index+1),type:'integer'}));
    return {type:kind,fields:{name},extraState:{name,parameters},
      inputs:Object.fromEntries(args.map((value,index)=>[argumentInput(index),encodeValue(value)]))};
  }

  function refreshCalls(){
    for(const block of workspace.getAllBlocks(false)){
      if(!callBlock(block))continue;
      const parameters=data.signature(block.getFieldValue('name'),block.type==='waffle_function_call');
      if(parameters)block.updateArguments(parameters);
    }
  }
  function checkImports(){
    const imports=workspace.getTopBlocks(false).filter(block=>block.type==='waffle_use').map(block=>block.getFieldValue('name'));
    const signature=JSON.stringify(imports);
    if(signature===previousImports)return;
    previousImports=signature;
    onImports(imports);
  }
  workspace.registerToolboxCategoryCallback('WAFFLE_ROUTINES',()=>{
    const list=[block('proc'),data.v3?{...block('fn',null,{result:0}),extraState:{parameters:[],returnType:'integer'}}:block('fn',null,{result:0}),block('use')];
    for(const [isFunction,kind] of [[false,'waffle_call'],[true,'waffle_function_call']]){
      const name=data.routineNames(isFunction)[0];
      if(name)list.push({kind:'block',...routineCall(kind,name)});
    }
    return list;
  });
  workspace.registerButtonCallback('WAFFLE_ADD_CONSTANT',()=>addConstant());
  workspace.registerToolboxCategoryCallback('WAFFLE_VARIABLES',()=>[
    {kind:'button',text:'Add constant',callbackKey:'WAFFLE_ADD_CONSTANT'},
    ...(data.gameScript?['globals','flags'].map((kind,index)=>block('declare',{kind,name:['score','ready'][index]},
      {value:[0,false][index]})):[]),
    ...Object.keys({...currentReferences.gameConstants,...constants}).map(name=>block('constant',{name})),
    block('set',null,{value:0}),block('change',null,{value:1}),block('get'),
    block('set',{scope:'flag'},{value:false}),
  ]);
  const declaresConstant=block=>block.type==='waffle_const_decl'||data.gameScript&&block.type==='waffle_declare'&&block.getFieldValue('kind')==='constants';
  function setConstants(next){
    constants=next??{};
    data.constantNames=Object.keys({...currentReferences.gameConstants,...constants});
  }
  function refreshConstants(){
    setConstants(Object.fromEntries(workspace.getTopBlocks(false).filter(declaresConstant)
      .map(block=>[block.getFieldValue('name'),true])));
    for(const reference of workspace.getAllBlocks(false).filter(block=>block.type==='waffle_constant')){
      const name=reference.getFieldValue('name');
      if(name&&!data.constantNames.includes(name))data.constantNames.push(name);
    }
  }
  function constantDeclaration(name,value){
    return {type:'waffle_const_decl',fields:{name},inputs:{value:typeof value==='number'?numericSlot(value):encodeValue(value)}};
  }
  function addConstant(){
    const name=nextConstantName(Object.keys({...currentReferences.gameConstants,...constants}));
    const below=workspace.getTopBlocks(false).map(block=>block.getRelativeToSurfaceXY().y+block.getHeightWidth().height);
    const block=Blockly.serialization.blocks.append({...constantDeclaration(name,0),x:24,y:Math.max(0,...below)+24},workspace);
    blockToolbox.clearSelection();
    workspace.centerOnBlock(block.id);
    block.select();
  }

  const registryData=data,extraTags=new Set();
  const known={names:new Set(),components:new Set()};
  let currentReferences=references;
  data.variableChoices=(scope,except)=>{
    const choices=new Set();
    if(scope==='flag'){
      (data.gameScript?Object.keys(data.manifestFlags??{}):currentReferences.flags??[]).forEach(name=>choices.add(name));
    }else if(scope.startsWith('global')){
      const globals=data.gameScript?data.manifestGlobals:data.globals;
      for(const [name,value] of Object.entries(globals??{}))if(globalScopes[constantType(value)]===scope)choices.add(name);
    }
    for(const block of workspace.getAllBlocks(false)){
      if(block===except)continue;
      const name=block.getFieldValue('name');
      if(!name||scriptNameError(name))continue;
      if(variableBlocks.has(block.type)&&block.getFieldValue('scope')===scope)choices.add(name);
      if(data.gameScript&&block.type==='waffle_declare'){
        const kind=block.getFieldValue('kind'),input=block.getInputTargetBlock('value');
        if(!input)continue;
        const type=constantType(readValue(input));
        if(kind==='globals'&&globalScopes[type]===scope||kind==='flags'&&scope==='flag'&&type==='boolean')choices.add(name);
      }
    }
    return [...choices].sort();
  };
  if(openFieldRename)data.renameField=(scope,oldName,origin)=>openFieldRename(oldName,name=>{
    if(origin.isDeadOrDying()||origin.getFieldValue('scope')!==scope||origin.getFieldValue('name')!==oldName)
      throw Error('This field changed. Open its picker to try again.');
    const reason=scriptNameError(name);
    if(reason)throw Error(reason+'.');
    if(name===oldName)return;
    if(data.variableChoices(scope).includes(name))throw Error(JSON.stringify(name)+' is already used in this script for that type.');
    const group=Blockly.Events.getGroup();
    Blockly.Events.setGroup(true);
    try{
      for(const block of workspace.getAllBlocks(false)){
        if(variableBlocks.has(block.type)&&block.getFieldValue('scope')===scope&&block.getFieldValue('name')===oldName)
          block.setFieldValue(name,'name');
      }
    }finally{Blockly.Events.setGroup(group);}
  });
  function remember(script) {
    const visit=value=>{
      if(!value||typeof value!=='object')return;
      const constant=value.constant??(value.type==='waffle_constant'?value.fields?.name:undefined);
      if(typeof constant==='string'&&!data.constantNames?.includes(constant))data.constantNames?.push(constant);
      if(typeof value.component==='string')known.components.add(value.component);
      if(value.call?.startsWith('entity.'))value.args?.forEach((arg,i)=>{
        const picker=queryPicker(value.call.slice(7),i), list={instance_ref:'names',component_ref:'components'}[picker];
        if(list&&typeof arg==='string'&&arg)known[list].add(arg);
      });
      Object.values(value).forEach(visit);
    };
    visit(script);
    for(const [key,values] of Object.entries(known))data[key]=[...new Set([...(currentReferences[key]??[]),...values])].sort();
  }
  const blockToolbox=workspace.getToolbox();
  const roots=new Set([eventBlock,worldHat,roomHat,tileHat,timerHat,inputHat,receivedHat,'waffle_tick','waffle_fall','waffle_init','waffle_game_startup','waffle_use','waffle_proc','waffle_fn']);
  const activeRoot=block=>declaresConstant(block)||block.type==='waffle_type_decl'||block.type==='waffle_clone_start'&&!data.roomScript&&!data.tileScript||
    data.module&&data.v3&&block.type==='waffle_object_decl'||data.gameScript&&(block.type==='waffle_declare'||block.type===legacyResourceDeclaration||collectionRoots.has(block.type)||configRoots.has(block.type)||block.type===controllerHat)||roots.has(block.type)&&(block.type!==receivedHat||block.getFieldValue('event'));
  let projectKeys=keys;
  const resourceNames=blocks=>blocks.filter(block=>block.type===legacyResourceDeclaration)
    .map(block=>block.getFieldValue('name')).filter(variableName);
  function refreshResourceKeys(names){
    data.keys=[...new Set([...projectKeys,...names])].sort();
  }
  function refreshGameConfiguration(declarations){
    if(!data.gameScript)return;
    data.actions=[...buttons,...Object.keys(declarations?.controls??{})];
    data.menus=Object.keys(declarations?.menus??{});
  }
  function updateDetachedAppearance(){
    for(const block of workspace.getAllBlocks(false)){
      if(block.type==='waffle_shader_pass')block.refreshShaderColors();
      block.getSvgRoot()?.classList.toggle('gw-detached',!block.getParent()&&!activeRoot(block));
      if(block.type==='waffle_param'){
        const routine=enclosingRoutine(block);
        if(routine)block.setParameterType(routine.parameters.find(param=>param.name===block.getFieldValue('name'))?.type);
        else if(block.parameterType)block.getSvgRoot()?.setAttribute('data-parameter-type',block.parameterType);
      }
    }
  }
  let compact=false,changing=false;
  function reportToolbox(){
    const index=blockToolbox.getToolboxItems().indexOf(blockToolbox.getSelectedItem());
    onToolboxChange(compact,index);
  }
  function selectCategory(index){
    if(index<0)blockToolbox.clearSelection();
    else blockToolbox.selectItemByPosition(index);
    reportToolbox();
  }
  function setRoomContext(roomScript,gameScript=false,tileScript=false,module=false){
    if(data.roomScript===roomScript&&data.gameScript===gameScript&&data.tileScript===tileScript&&Boolean(data.module)===module)return;
    data.roomScript=roomScript;
    data.gameScript=gameScript;
    data.tileScript=tileScript;
    data.module=module;
    blockToolbox.clearSelection();
    workspace.updateToolbox({kind:'categoryToolbox',contents:toolbox(roomScript,gameScript,tileScript,module,data.pixelUnits,module&&data.v3?data.moduleName:'')});
    reportToolbox();
  }
  workspace.addChangeListener(event=>{
    if(event.type===Blockly.Events.TOOLBOX_ITEM_SELECT)reportToolbox();
    if (!changing && !event.isUiEvent && [Blockly.Events.BLOCK_CREATE,Blockly.Events.BLOCK_DELETE,Blockly.Events.BLOCK_CHANGE,Blockly.Events.BLOCK_MOVE].includes(event.type)) {
      if(event.type===Blockly.Events.BLOCK_CHANGE){
        const block=workspace.getBlockById(event.blockId);
        if(event.recordUndo&&event.element==='field'&&event.name==='scope'&&variableBlocks.has(block?.type)&&
          block.getFieldValue('scope')===event.newValue){
          const field=block.getField('name');
          if(field.getValue()&&!data.variableChoices(event.newValue,block).includes(field.getValue())){
            const group=Blockly.Events.getGroup();
            Blockly.Events.setGroup(event.group);
            try{field.getOptions(false);field.setValue('');}
            finally{Blockly.Events.setGroup(group);}
          }
        }
      }
      if(event.type===Blockly.Events.BLOCK_CREATE){
        const created=workspace.getBlockById(event.blockId);
        if(definitionBlock(created)){
          const base=created.getFieldValue('name');
          const used=new Set(declarations().filter(block=>block!==created).map(block=>block.getFieldValue('name')));
          let name=base;
          for(let index=2;used.has(name);index++)name=base+'_'+index;
          if(name!==base)created.setFieldValue(name,'name');
        }
      }
      if(data.gameScript||data.module&&data.v3){
        try{data.collectionDefinitions=readCollectionDeclarations(workspace.getTopBlocks(false));}catch{}
        const roots=workspace.getTopBlocks(false);
        refreshGameConfiguration(readGameConfiguration(roots));
        refreshResourceKeys(resourceNames(roots));
      }
      const priorNames=data.constantNames.join('\0');
      refreshConstants();
      if(priorNames!==data.constantNames.join('\0')&&blockToolbox.getSelectedItem()?.getName?.()==='Variables')blockToolbox.refreshSelection();
      checkImports();
      updateDetachedAppearance();
      onChange();
    }
  });
  let lastWidth=0,fitPending=false,resizeFrame=0;
  function fit(){
    workspace.getToolbox()?.clearSelection();
    workspace.zoomToFit();
  }
  function autoFormat(){
    Blockly.renderManagement.triggerQueuedRenders();
    const stacks=workspace.getTopBlocks(false);
    const bounds=new Map(stacks.map(block=>[block,block.getBoundingRectangle()]));
    const canvasOrder=(a,b)=>bounds.get(a).top-bounds.get(b).top||bounds.get(a).left-bounds.get(b).left;
    const key=block=>[block.type,...['event','action','edge','player','name'].map(field=>block.getFieldValue(field)??'')].join(':');
    const byKey=(a,b)=>key(a).localeCompare(key(b))||canvasOrder(a,b);
    const active=stacks.filter(activeRoot).sort(byKey);
    const definitions=new Map(active.filter(definitionBlock).map(block=>[block.getFieldValue('name'),block]));
    const eventPriority=block=>block.type==='waffle_init'?0:block.type==='waffle_game_startup'?1:
      block.getFieldValue('event')==='start'?2:block.type==='waffle_tick'?3:4;
    const entries=active.filter(block=>!definitionBlock(block)&&block.nextConnection&&!block.previousConnection)
      .sort((a,b)=>eventPriority(a)-eventPriority(b)||byKey(a,b));
    const ordered=new Set();
    for(const entry of entries){
      ordered.add(entry);
      // Use direct call sites as a reading-order hint. Don't follow calls into other routines.
      for(const call of entry.getDescendants(false).filter(callBlock)){
        const definition=definitions.get(call.getFieldValue('name'));
        if(definition&&(definition.type==='waffle_fn')===(call.type==='waffle_function_call'))ordered.add(definition);
      }
    }
    active.forEach(block=>ordered.add(block));
    const loose=stacks.filter(block=>!activeRoot(block)).sort(canvasOrder);
    const margin=24,gap=36;
    const nextY=[margin,margin];
    let leftWidth=0;
    const placements=[...ordered,...loose].map(block=>{
      const column=nextY[0]<=nextY[1]?0:1;
      const y=nextY[column];
      const {left,right,top,bottom}=bounds.get(block);
      nextY[column]+=bottom-top+gap;
      if(!column)leftWidth=Math.max(leftWidth,right-left);
      return {block,column,y,left,top};
    });
    const rightColumn=margin+leftWidth+gap;
    const group=Blockly.Events.getGroup();
    Blockly.Events.setGroup(true);
    try{
      for(const {block,column,y,left,top} of placements){
        const dx=(column?rightColumn:margin)-left,dy=y-top;
        if(dx||dy)block.moveBy(dx,dy);
      }
    }finally{Blockly.Events.setGroup(group);}
    fit();
  }
  function resize(){
    if(!node.clientWidth||!node.clientHeight)return;
    Blockly.svgResize(workspace);
    const narrow=node.clientWidth<540;
    if(compact!==narrow){
      compact=narrow;
      blockToolbox.setVisible(!narrow);
      reportToolbox();
    }
    const width=workspace.getMetricsManager().getViewMetrics().width;
    if(width!==lastWidth){
      lastWidth=width;
      const flyout=workspace.getFlyout();
      if(flyout?.isVisible())flyout.reflow();
    }
    if(fitPending){
      fitPending=false;
      const bounds=workspace.getBlocksBoundingBox();
      if((bounds.right-bounds.left)*workspace.scale+32>width)fit();
    }
  }
  const observer=new ResizeObserver(resize);
  const hideTooltip=()=>Blockly.Tooltip.hide();
  node.addEventListener('pointerleave',hideTooltip);
  function controlWheel(event){
    if(!(event.ctrlKey||event.metaKey)||!event.deltaY||event.target.closest?.('.blocklyDropDownDiv,.blocklyWidgetDiv'))return;
    event.preventDefault();
    event.stopPropagation();
    const box=workspace.getParentSvg().getBoundingClientRect();
    const amount=wheelPixels(event,box.height);
    workspace.zoom(event.clientX-box.left,event.clientY-box.top,-Math.max(-1.25,Math.min(1.25,amount/240)));
  }
  node.addEventListener('wheel',controlWheel,{capture:true,passive:false});
  observer.observe(node);
  let disposed=false;
  async function load(script) {
    if(disposed)return false;
    blockSelection.clear();
    Object.values(known).forEach(values=>values.clear());
    data.collectionDefinitions=script.collections;
    refreshGameConfiguration(script.declarations);
    refreshResourceKeys(data.gameScript?Object.keys(script.declarations?.resources??{}):[]);
    changing = true;
    setConstants(script.constants);
    loadingRoutines=script.routines??{};
    importsDuringLoad=new Set(script.imports);
    remember(script);
    Blockly.Events.disable();
    try {
      const scriptLayout=script.layout??{};
      const place=[];
      const savedBlocks = Object.entries(script.events ?? {}).map(([event,items])=>{
        const position=scriptLayout[event];
        if(!position)place.push(event);
        const next = encodeStack(items);
        if(event==='clone_start')return {type:'waffle_clone_start',id:event,
          ...(position?{x:position[0],y:position[1]}:{}),...(next?{next:{block:next}}:{})};
        if(controllerEvent(event)){
          const [edge,player]=event.split('.');
          return {type:controllerHat,id:event,...(position?{x:position[0],y:position[1]}:{}),fields:{edge,player},...(next?{next:{block:next}}:{})};
        }
        const input=inputEvent(event),received=receivedEvent(event),timer=timerEvent(event),[edge,action]=event.split('.');
        return {type:timer?timerHat:received?receivedHat:input?inputHat:event==='tick'?'waffle_tick':event==='fall'?'waffle_fall':event==='init'?'waffle_init':event==='game_startup'?'waffle_game_startup':data.tileScript&&tileEvents.includes(event)?tileHat:data.roomScript&&roomEvents.includes(event)?roomHat:worldEvents.includes(event)?worldHat:eventBlock,
          id:event,...(position?{x:position[0],y:position[1]}:{}),fields:timer?{mode:edge,seconds:Number(action)/60}:received?{event:action}:input?{edge,action}:['tick','init','game_startup'].includes(event)?{}:{event},...(next ? {next:{block:next}} : {})};
      });
      const add=(key,data)=>{
        const position=scriptLayout[key];
        if(!position)place.push(key);
        savedBlocks.push({...data,id:key,...(position?{x:position[0],y:position[1]}:{})});
      };
      if(data.gameScript||data.module&&data.v3){
        for(const [name,fields] of Object.entries(script.collections?.types??{})){
          const properties=declarationStack(Object.entries(fields).map(([name,field])=>({type:'waffle_object_property',
            fields:{name,kind:field.type},inputs:{default:encodeValue(field.default??null)}})));
          add('object:'+name,{type:'waffle_object_decl',fields:{name},inputs:properties?{properties:{block:properties}}:{}});
        }
      }
      if(data.gameScript){
        for(const [name,types] of Object.entries(script.collections?.inventories??{})){
          const allowed=declarationStack(types.map(kind=>({type:'waffle_inventory_type',fields:{kind}})));
          add('inventory:'+name,{type:'waffle_inventory_decl',fields:{name},inputs:allowed?{allowed:{block:allowed}}:{}});
        }
        for(const [name,kind] of Object.entries(script.collections?.arrays??{}))
          add('array:'+name,{type:'waffle_array_decl',fields:{name,kind}});
        for(const owner of ['game','players'])if(script.collections?.[owner])
          add('properties:'+owner,{type:'waffle_properties_decl',fields:{owner,kind:script.collections[owner]}});
        for(const [name,keys] of Object.entries(script.declarations?.controls??{})){
          const entries=declarationStack(keys.map(button=>({type:'waffle_input_binding',fields:{button}})));
          add('config:'+name,{type:'waffle_bind_input',fields:{name},inputs:entries?{entries:{block:entries}}:{}});
        }
        for(const [name,{title,options,fullScreen}] of Object.entries(script.declarations?.menus??{})){
          const entries=declarationStack(options.map(label=>({type:'waffle_menu_option',fields:{label}})));
          add('menu:'+name,{type:'waffle_define_menu',fields:{name,title,layout:fullScreen?'screen':'overlay'},inputs:entries?{entries:{block:entries}}:{}});
        }
        for(const kind of ['globals','flags','events','resources']){
          for(const [name,value] of Object.entries(script.declarations?.[kind]??{})){
            add('declaration:'+kind+':'+name,{type:'waffle_declare',fields:{kind,name},inputs:{value:encodeValue(value)}});
          }
        }
      }
      for(const [name,value] of Object.entries(script.constants??{}))add('declaration:constants:'+name,constantDeclaration(name,value));
      for(const [name,type] of Object.entries(script.types??{})){
        const declaration=formatScript({types:{[name]:type}}).replace(/\s*\n\s*/g,' ').trim();
        add('type:'+name,{type:'waffle_type_decl',fields:{declaration}});
      }
      for(const name of script.imports??[])add('use:'+name,{type:'waffle_use',fields:{name}});
      for(const [name,r] of Object.entries(script.routines??{})){
        const next=r.body && encodeStack(r.body);
        const signature={fields:{name},extraState:{parameters:routineParameters(r),...(r.returnType?{returnType:r.returnType}:{})}};
        add('routine:'+name,r.body?{type:'waffle_proc',...signature,...(next?{next:{block:next}}:{})}:
          {type:'waffle_fn',...signature,inputs:{result:encodeValue(r.result)}});
      }
      for(const block of savedBlocks)upgradeBlock(block);
      Blockly.serialization.workspaces.load({blocks:{languageVersion:0,blocks:[]}},workspace);
      workspace.setResizesEnabled(false);
      const roots=[...savedBlocks];
      for(const state of script.detached??[]){
        const block=structuredClone(state);upgradeBlock(block);
        if(Blockly.Blocks[block.type])roots.push(block);
      }
      // Blockly's SVG work needs the DOM. Attach root stacks in short
      // batches and release its global event lock before yielding a frame.
      let deadline=performance.now()+8;
      for(let index=0;index<roots.length;index++){
        Blockly.serialization.blocks.append(roots[index],workspace,{recordUndo:false});
        if(index+1<roots.length&&performance.now()>=deadline){
          Blockly.Events.enable();
          await new Promise(resolve=>requestAnimationFrame(()=>setTimeout(resolve,0)));
          Blockly.Events.disable();
          if(disposed)return false;
          deadline=performance.now()+8;
        }
      }
      updateDetachedAppearance();
      if(place.length){
        Blockly.renderManagement.triggerQueuedRenders();
        const below = workspace.getTopBlocks(false).filter(block=>Object.hasOwn(scriptLayout,block.id))
          .map(block=>block.getRelativeToSurfaceXY().y+block.getHeightWidth().height+32);
        let y=Math.max(24,...below);
        for(const id of place){
          const block=workspace.getBlockById(id);
          block.moveBy(24,y);
          y+=block.getHeightWidth().height+32;
        }
      }
      remember(null);refreshConstants();refreshCalls();refreshGameConfiguration(script.declarations);
      refreshResourceKeys(data.gameScript?resourceNames(workspace.getTopBlocks(false)):[]);
    } finally { if(!disposed)workspace.setResizesEnabled(true);Blockly.Events.enable(); changing = false; loadingRoutines=null;importsDuringLoad=undefined; }
    checkImports();
    fitPending=true;
    cancelAnimationFrame(resizeFrame);
    resizeFrame=requestAnimationFrame(resize);
    return true;
  }
  function encodeStack(items) {
    let next;
    for (const {op,...data} of [...items].reverse()) {
      if((op==='animate'||op==='animate_once') && data.tag){extraTags.add(data.tag);if(!registryData.animations.includes(data.tag))registryData.animations.push(data.tag);}
      if(op==='call'){
        next={...routineCall('waffle_call',data.name,data.args),...(next?{next:{block:next}}:{})};
        continue;
      }
      const inputs = {}, fields = {};
      let extraState;
      let type=commandType(op);
      const value = (key,fallback,type)=>{
        const input=data[key]===undefined||(op==='set_room_exit'&&key==='seamless'&&data[key]===null)?fallback:data[key];
        inputs[key]=type==='number'?numericSlot(input,fallback,importsDuringLoad):encodeValue(input,fallback);
      };
      const stack = key=>{const block=encodeStack(data[key]??[]);if(block)inputs[key]={block};};
      if(op==='return'&&Object.hasOwn(data,'value')){type='waffle_return_value';value('value',0);}
      else if(op==='init_properties')stack('body');
      else if(op==='init_property'){
        if(data.name==='mode'){type='waffle_init_body';fields.mode=data.value;}
        else{
          fields.name=data.name;
          if(initialEnumOptions(data.name))fields.choice=data.value;
          else value('value',1);
        }
      }else if(op==='apply_shaders'||op==='apply_background_shaders'){
        Object.assign(inputs,encodeShaderPipeline({passes:data.passes},registryData.shaders,encodeValue));
      }else if (logicStatements.has(op)) {
        if (op==='set' || op==='change') {
          fields.scope=data.scope; fields.name=data.name;
          value('value',variableDefault(data.scope,op==='change'?1:0));
        }
        if(op==='let'){
          fields.name=data.name;
          value('value',0);
        }
        if (op==='wait') value('ticks',1);
        if (op==='wait_seconds') value('seconds',1);
        if (op==='while') { value('condition',false); stack('body'); }
        if (op==='repeat') { value('times',1); stack('body'); }
        if(op==='for_range'){
          fields.name=data.name;
          value('first',1);value('last',10);value('step',1);stack('body');
        }
        if (op==='for_contact') stack('body');
        if (op==='for_entity') {
          type='waffle_for_entity_'+data.by;
          if(data.by!=='players'){
            if(data.by!=='clones_of')fields.clones=data.clones??'all';
            const picker=groupPicker[data.by];
            if(picker&&typeof data.match==='string')inputs.match=referenceSlot(picker,data.match);
            else value('match',data.by==='clones_of'?0:'');
          }
          stack('body');
        }
        if(op==='match'){
          value('subject',0);
          extraState={arms:data.arms.map((_,index)=>index+1)};
          for(const [index,arm] of data.arms.entries()){
            fields[matchArmPattern(index+1)]=formatMatchPatterns(arm.patterns);
            const body=encodeStack(arm.body??[]);
            if(body)inputs[matchArmBody(index+1)]={block:body};
          }
        }
        if(op==='if'){
          const {branches,otherwise}=conditionalBranches(data);
          extraState={branches:branches.slice(1).map((_,i)=>i+1),otherwise:Boolean(otherwise)};
          branches.forEach((branch,index)=>{
            inputs[index?branchCondition(index):'condition']=encodeValue(branch.condition??false,false);
            const body=encodeStack(branch.body??[]);
            if(body)inputs[index?branchBody(index):'body']={block:body};
          });
          const body=encodeStack(otherwise??[]);
          if(body)inputs.otherwise={block:body};
        }
      } else if (Object.hasOwn(Blocks,op)) {
        if(Object.hasOwn(entityFieldKind,op)){
          type=entityFieldCommand;
          fields.kind=entityFieldKind[op];
        }else if(Object.hasOwn(entityTagAction,op)){
          type=entityTagCommand;
          fields.operation=op;
        }
        for (const [key,type,fallback,optional] of Blocks[op][1]) {
          const initial=physicsArgumentDefault(op,key,fallback,currentReferences.pixelUnits);
          if(op==='follow_player' && typeof (data[key]??fallback)==='number')inputs[key]={shadow:playerShadow(data[key]??fallback)};
          else if(colorInput(op,key)&&typeof (data[key]??fallback)==='string'&&/^#[0-9a-f]{6}$/i.test(data[key]??fallback))
            inputs[key]=colorSlot(data[key]??fallback);
          else if (valueInput(type) || key===messageInputs[op]) value(key,optional&&op!=='set_room_exit'?null:initial,type);
          else fields[key]=data[key]??fallback;
        }
      } else continue;
      next = {type,fields,inputs,...(extraState?{extraState}:{}),...(next ? {next:{block:next}} : {})};
    }
    return next;
  }
  function decodeStack(first) {
    const result=[];
    for (let block=first;block;block=block.getNextBlock()) {
      const kind=block.type.slice(7);
      const messageBlock=kind.endsWith('_text')&&Object.hasOwn(messageInputs,kind.slice(0,-5));
      const op=block.type===entityFieldCommand?'set_entity_'+block.getFieldValue('kind'):
        block.type===entityTagCommand?block.getFieldValue('operation'):messageBlock?kind.slice(0,-5):kind;
      const field=key=>block.getFieldValue(key);
      const value=(key,fallback)=>block.getInputTargetBlock(key) ? readValue(block.getInputTargetBlock(key)) : fallback;
      const stack=key=>decodeStack(block.getInputTargetBlock(key));
      if(op==='init_properties')result.push({op,body:stack('body')});
      else if(op==='init_body')result.push({op:'init_property',name:'mode',value:field('mode')});
      else if(op==='init_property')result.push({op,name:field('name'),value:field('choice')??value('value',1)});
      else if(op==='apply_shaders'||op==='apply_background_shaders')result.push(decodeShaderPipeline(block,registryData.shaders));
      else if(op==='call')result.push({op,name:field('name'),args:callArguments(block)});
      else if (op==='set' || op==='change') result.push({op,scope:field('scope'),name:field('name'),value:value('value',variableDefault(field('scope'),op==='change'?1:0))});
      else if(op==='let')result.push({op,name:field('name'),value:value('value',0)});
      else if (op==='wait') result.push({op,ticks:value('ticks',1)});
      else if (op==='wait_seconds') result.push({op,seconds:value('seconds',1)});
      else if(op==='return_value')result.push({op:'return',value:value('value',0)});
      else if (controlTransfers.includes(op)) result.push({op});
      else if (op==='repeat') result.push({op,times:value('times',1),body:stack('body')});
      else if(op==='for_range')result.push({op,name:field('name'),first:value('first',1),last:value('last',10),step:value('step',1),body:stack('body')});
      else if(op==='match')result.push({op,subject:value('subject',0),arms:block.armIds.map(id=>({
        patterns:parseMatchPatterns(field(matchArmPattern(id))),body:stack(matchArmBody(id)),
      }))});
      else if(op==='if'||op==='if_then'){
        const head={op:'if',condition:value('condition',false),body:stack('body')};
        let tail=head;
        for(const id of block.branchIds??[]){
          const branch={op:'if',condition:value(branchCondition(id),false),body:stack(branchBody(id))};
          tail.otherwise=[branch];
          tail=branch;
        }
        if(block.hasElse)tail.otherwise=stack('otherwise');
        result.push(head);
      }
      else if(op==='while')result.push({op,condition:value('condition',false),body:stack('body')});
      else if(op==='for_contact')result.push({op,body:stack('body')});
      else if(op.startsWith('for_entity_')){
        const by=op.slice('for_entity_'.length);
        const selector=by==='players'?{}:{match:value('match',by==='clones_of'?0:''),clones:field('clones')??'all'};
        result.push({op:'for_entity',by,...selector,body:stack('body')});
      }
      else result.push({op,...Object.fromEntries(Blocks[op][1].map(([key,type,fallback,optional])=>
        [key,valueInput(type) || (messageBlock && key===messageInputs[op]) ? value(key,optional&&op!=='set_room_exit'?null:physicsArgumentDefault(op,key,fallback,data.pixelUnits)) : field(key)]))});
    }
    return result;
  }
  function save() {
    const events = {}, layout = {}, routines=Object.create(null),types=Object.create(null),imports=[],detached=[];
    const defined=Object.fromEntries(['globals','flags','events','constants','resources'].map(kind=>[kind,Object.create(null)]));
    for (const hat of workspace.getTopBlocks(true)) {
      const name=hat.getFieldValue('name'),position=hat.getRelativeToSurfaceXY();
      if((data.gameScript||data.module&&data.v3)&&collectionRoots.has(hat.type)){
        const key=hat.type==='waffle_properties_decl'?'properties:'+hat.getFieldValue('owner'):hat.type.slice(7,-5)+':'+name;
        layout[key]=[position.x,position.y];continue;
      }
      if(data.gameScript&&configRoots.has(hat.type)){
        layout[(hat.type==='waffle_bind_input'?'config:':'menu:')+name]=[position.x,position.y];continue;
      }
      if(hat.type==='waffle_type_decl'){
        const entries=Object.entries(parseScript(hat.getFieldValue('declaration')).types??{});
        if(entries.length!==1)throw Error('Declare one enum or bitflags type per block');
        const [[id,type]]=entries;
        if(Object.hasOwn(types,id))throw Error('Duplicate type '+id);
        types[id]=type;layout['type:'+id]=[position.x,position.y];continue;
      }
      if(hat.type==='waffle_use'){imports.push(name);layout['use:'+name]=[position.x,position.y];continue;}
      if(declaresConstant(hat)||data.gameScript&&(hat.type==='waffle_declare'||hat.type===legacyResourceDeclaration)){
        const kind=declaresConstant(hat)?'constants':hat.type===legacyResourceDeclaration?'resources':hat.getFieldValue('kind');
        const value=readValue(hat.getInputTargetBlock('value'));
        const reason=['events','resources'].includes(kind)
          ? variableName(name)?null:'Use up to 64 letters, digits, or underscores, starting with a letter or underscore'
          : scriptNameError(name);
        if(reason)throw Error('Name '+JSON.stringify(name)+': '+reason);
        if(Object.hasOwn(defined[kind],name))throw Error('The name '+JSON.stringify(name)+' is already declared in this group');
        if(!constantType(value)||(kind==='flags'&&typeof value!=='boolean')||(['events','resources'].includes(kind)&&typeof value!=='string'))
          throw Error('Declaration '+JSON.stringify(name)+' needs a '+(kind==='flags'?'boolean':kind==='events'||kind==='resources'?'text':'literal')+' value');
        defined[kind][name]=value;layout['declaration:'+kind+':'+name]=[position.x,position.y];continue;
      }
      if(['waffle_proc','waffle_fn'].includes(hat.type)){
        if(Object.hasOwn(routines,name))throw Error('Duplicate routine '+name);
        const signature=routineSignature(hat.parameters);
        routines[name]=hat.type==='waffle_proc'?{...signature,body:decodeStack(hat.getNextBlock())}:
          {...signature,...(hat.returnType?{returnType:hat.getFieldValue('returnType')}:{ }),result:readValue(hat.getInputTargetBlock('result'))};
        layout['routine:'+name]=[position.x,position.y];continue;
      }
      if(!activeRoot(hat)){
        const data=Blockly.serialization.blocks.save(hat,{addCoordinates:true,saveIds:false});
        if(data)detached.push(data);
        continue;
      }
      const event = hat.type==='waffle_clone_start'?'clone_start':hat.type===controllerHat?hat.getFieldValue('edge')+'.'+hat.getFieldValue('player'):
        hat.type===timerHat?hat.getFieldValue('mode')+'.'+Math.round(hat.getFieldValue('seconds')*60):hat.type===receivedHat?'received.'+hat.getFieldValue('event'):hat.type==='waffle_tick'?'tick':hat.type==='waffle_fall'?'fall':hat.type==='waffle_init'?'init':hat.type==='waffle_game_startup'?'game_startup':hat.type===inputHat?hat.getFieldValue('edge')+'.'+hat.getFieldValue('action'):hat.getFieldValue('event');
      if (Object.hasOwn(events,event)) throw Error(`Use one stack for “${eventLabels[event]??event}”`);
      const p = hat.getRelativeToSurfaceXY();
      layout[event] = [p.x,p.y];
      events[event] = decodeStack(hat.getNextBlock());
    }
    const gameDeclarations=data.gameScript?{globals:defined.globals,flags:defined.flags,events:defined.events,resources:defined.resources,
      ...readGameConfiguration(workspace.getTopBlocks(false),true)}:null;
    const savedConstants=defined.constants;
    const collections=(data.gameScript||data.module&&data.v3)?readCollectionDeclarations(workspace.getTopBlocks(false),true):null;
    const hasCollections=collections&&(Object.keys(collections.types).length||Object.keys(collections.arrays).length||Object.keys(collections.inventories).length||collections.game||collections.players);
    if(data.v3){const recursive=new Set(recursiveRoutines({routines}));for(const hat of declarations())hat.setWarningText(recursive.has(hat.getFieldValue('name'))?'Recursion is not supported.':null,'recursion');}
    return {events,layout,routines,imports,...(Object.keys(types).length?{types}:{}),...(hasCollections?{collections}:{}),...(gameDeclarations?{declarations:gameDeclarations}:{}),...(Object.keys(savedConstants).length?{constants:savedConstants}:{}),...(detached.length?{detached}:{})};
  }
  function editRoutine(id,name,parameters){
    const definition=workspace.getBlockById(id);
    if(!definitionBlock(definition))return;
    const reason=routineNameError(name);
    if(reason)throw Error(reason);
    if(declarations().some(block=>block!==definition&&block.getFieldValue('name')===name))throw Error('This routine name is already used');
    const oldName=definition.getFieldValue('name');
    const rename=new Map(parameters.filter(param=>param.original&&param.original!==param.name).map(param=>[param.original,param.name]));
    const configured=parameters.map(({name,type})=>({name,type}));
    Blockly.Events.disable();
    try{
      definition.setFieldValue(name,'name');
      definition.updateSignature(configured);
      for(const child of definition.getDescendants(false)){
        if(child.type!=='waffle_param')continue;
        const key=child.getFieldValue('name');
        if(rename.has(key))child.setFieldValue(rename.get(key),'name');
        else if(!configured.some(param=>param.name===key))child.unplug();
      }
      for(const block of workspace.getAllBlocks(false)){
        if(!callBlock(block)||block.getFieldValue('name')!==oldName||
          (block.type==='waffle_function_call')!==(definition.type==='waffle_fn'))continue;
        block.editingSignature=true;
        if(name!==oldName){block.rememberedName=name;block.setFieldValue(name,'name');}
        block.updateArguments(configured,rename);
        block.editingSignature=false;
      }
      updateDetachedAppearance();
    }finally{Blockly.Events.enable();}
    onChange();
  }

  function setRoutineModules(modules){
    externalRoutines=modules;
    if(changing||disposed)return;
    Blockly.Events.disable();
    try{refreshCalls();}finally{Blockly.Events.enable();}
  }

  function upgradeBlock(block){
    if(!block||typeof block!=='object')return;
    const command=block.type?.slice(7);
    if(Object.hasOwn(entityFieldKind,command)){
      block.type=entityFieldCommand;
      block.fields={...block.fields,kind:entityFieldKind[command]};
    }else if(Object.hasOwn(entityTagAction,command)){
      block.type=entityTagCommand;
      block.fields={...block.fields,operation:command};
    }
    if(block.type==='waffle_actor'&&block.fields?.actor==='id'){
      block.type='waffle_self';
      delete block.fields.actor;
    }
    if(block.type==='waffle_declare'&&block.fields?.kind==='resources'){
      block.type=legacyResourceDeclaration;
      delete block.fields.kind;
    }
    if(block.type==='waffle_if_then'){
      block.type='waffle_if';
      block.extraState={otherwise:false};
    }
    if(block.type==='waffle_init_property'&&initialEnumOptions(block.fields?.name)){
      const input=block.inputs?.value;
      if(input){
        const previous=input.block??input.shadow;
        if(previous?.type==='waffle_string')block.fields.choice=previous.fields?.value;
        delete block.inputs.value;
      }
    }
    if(data.roomScript&&block.type==='waffle_actor'&&roomReadings.includes(block.fields?.actor))block.type='waffle_room_reading';
    if(data.roomScript&&block.type===worldHat&&roomEvents.includes(block.fields?.event))block.type=roomHat;
    if((block.type==='waffle_call'||block.type==='waffle_function_call')&&!block.extraState){
      const name=block.fields?.name??'';
      const old=block.inputs??{};
      const pairs=['a','b'].map(key=>old[key]).filter(Boolean);
      block.extraState={name,parameters:pairs.map((_,index)=>({name:'Argument '+(index+1),type:'integer'}))};
      block.inputs=Object.fromEntries(pairs.map((input,index)=>[argumentInput(index),input]));
    }
    if((block.type==='waffle_proc'||block.type==='waffle_fn')&&!block.extraState){
      let parameters=[];
      try{parameters=routineParameters(parseParameters(block.fields?.params??''));}catch{}
      block.extraState={parameters};
      if(block.fields)delete block.fields.params;
    }
    for(const input of Object.values(block.inputs??{})){
      upgradeBlock(input.block);
      upgradeBlock(input.shadow);
    }
    upgradeBlock(block.next?.block);
  }
  function updateRegistry(sprites,items,actions,tags,keys,menus,references){
      const shaderChanged=JSON.stringify(data.shaders)!==JSON.stringify(references.shaders);
      currentReferences=references;projectKeys=keys;
      Object.assign(data,{sprites,items,actions,menus,...references,animations:[...new Set([...tags,...extraTags])]});
      if(changing)return;
      remember(null);
      refreshConstants();
      refreshResourceKeys(data.gameScript?resourceNames(workspace.getTopBlocks(false)):[]);
      if(shaderChanged)for(const block of workspace.getAllBlocks(false)){
        if(block.type==='waffle_shader_pass')block.configureShader(block.getFieldValue('shader'));
      }
    }
  return {load,save,fit,autoFormat,selectCategory,editRoutine,setRoutineModules,setRoomContext,addConstant,updateRegistry,draft:()=>({...Blockly.serialization.workspaces.save(workspace),collectionDefinitions:data.collectionDefinitions}),
    restoreDraft(value){blockSelection.clear();Blockly.Events.disable();try{
      const draft=structuredClone(value);
      const previousConstants=draft.scriptConstants??{};
      setConstants(previousConstants);
      if(draft.collectionDefinitions)data.collectionDefinitions=draft.collectionDefinitions;
      delete draft.collectionDefinitions;
      delete draft.scriptConstants;
      remember(draft.blocks);
      for(const block of draft.blocks?.blocks??[])upgradeBlock(block);
      Blockly.serialization.workspaces.load(draft,workspace);
      if(!data.gameScript){
        const present=new Set(workspace.getTopBlocks(false).filter(declaresConstant).map(block=>block.getFieldValue('name')));
        let y=Math.max(0,...workspace.getTopBlocks(false).map(block=>block.getRelativeToSurfaceXY().y+block.getHeightWidth().height));
        for(const [name,value] of Object.entries(previousConstants))if(!present.has(name)){
          const block=Blockly.serialization.blocks.append({...constantDeclaration(name,value),x:24,y:y+24},workspace);
          y+=block.getHeightWidth().height+24;
        }
      }
      refreshConstants();
      refreshCalls();
      checkImports();
      updateDetachedAppearance();
    }finally{Blockly.Events.enable();}},
    dispose:()=>{disposed=true;blockSelection.dispose();observer.disconnect();node.removeEventListener('pointerleave',hideTooltip);node.removeEventListener('wheel',controlWheel,true);hideTooltip();cancelAnimationFrame(resizeFrame);workspace.dispose();}};
}
