import * as Blockly from 'blockly/core';
import {readValue,slot} from './logic-blocks.js';
import {ColorPicker} from './block-picker.js';

const parameterNames = parameter => Array.from({length:parameter.lanes},(_,index)=>
  'param:'+parameter.name+':'+index);

const parameters = definition => definition?.parameters.filter(parameter=>!parameter.automatic&&!parameter.hidden)??[];
const presetLabels={
  strength:'Strength (%)', speed:'Speed (×)', direction:'Direction (°)',
  spacing:'Spacing (px)', radius:'Radius (%)',
};
const labelFor=(shader,parameter,lane)=>{
  if(parameter.color)return ['Red','Green','Blue','Alpha'][lane];
  if(shader.startsWith('preset:')){
    if(Object.hasOwn(presetLabels,parameter.name))return presetLabels[parameter.name];
  }
  return parameter.name+(parameter.lanes===1?'':' '+['X','Y','Z','W'][lane]);
};
const defaultShadow=value=>({type:'waffle_integer',fields:{value}});

class ShaderColorField extends ColorPicker {
  constructor(block,keys,label){
    super('#000000');
    this.SERIALIZABLE=false;
    this.block=block;
    this.keys=keys.slice(0,3);
    this.colorLabel=label;
  }
  getDisplayText_(){return this.getValue()?'Choose color…':'RGB expressions';}
  literals(){
    return this.keys.map(key=>{
      const child=this.block.getInputTargetBlock(key);
      return ['waffle_real','waffle_integer','waffle_whole'].includes(child?.type)?child:null;
    });
  }
  refresh(){
    const literals=this.literals();
    const hex=literals.every(Boolean)?'#'+literals.map(child=>
      Math.round(Math.min(1,Math.max(0,Number(child.getFieldValue('value'))))*255).toString(16).padStart(2,'0')
    ).join(''):'';
    this.setValue(hex,false);
  }
  showEditor_(){
    this.refresh();
    if(this.getValue())super.showEditor_();
  }
  applyColor(hex){
    const literals=this.literals();
    if(!literals.every(Boolean))return;
    const previous=Blockly.Events.getGroup();
    if(!previous)Blockly.Events.setGroup(true);
    try{
      for(const [index,child] of literals.entries()){
        const value=parseInt(hex.slice(1+index*2,3+index*2),16)/255;
        if(child.type==='waffle_whole'&&!Number.isInteger(value)){
          const connection=child.outputConnection.targetConnection;
          child.dispose(false);
          const real=Blockly.serialization.blocks.append({type:'waffle_real',fields:{value}},this.block.workspace);
          connection.connect(real.outputConnection);
        }else child.setFieldValue(value,'value');
      }
      this.refresh();
    }finally{Blockly.Events.setGroup(previous);}
  }
}

export function registerShaderBlocks(registry, menu) {
  for(const op of ['apply_shaders','apply_background_shaders'])Blockly.Blocks['waffle_'+op] = {init(){
    const data=registry(this);
    this.appendDummyInput().appendField(op==='apply_background_shaders'?'Apply background shaders in order':data.gameScript?'Apply display shaders in order':'Apply room shaders in order');
    this.appendStatementInput('passes').setCheck('waffle_shader_pass');
    this.setPreviousStatement(true,'waffle');
    this.setNextStatement(true,'waffle');
    this.setStyle('shaders');
    this.setTooltip('Replace this pipeline. The top pass runs first. An empty pipeline clears it.');
  }};
  Blockly.Blocks.waffle_shader_pass = {init(){
    const data=registry(this);
    this.jsonInit({
      message0:'Shader pass %1',
      args0:[menu('shader',()=>Object.keys(data.shaders??{}),'Choose shader',
        ()=>Object.fromEntries(Object.entries(data.shaders??{}).map(([key,value])=>[key,value.title??key])))],
      previousStatement:'waffle_shader_pass',nextStatement:'waffle_shader_pass',style:'shaders',
    });
    this.getField('shader').setValidator(value=>{
      this.configureShader(value);
      return value;
    });
    this.configureShader(this.getFieldValue('shader'));
    this.setOnChange(event=>{if(!event.isUiEvent)this.refreshShaderColors();});
  },
  configureShader(value){
    const definition=registry(this).shaders?.[value], declared=parameters(definition);
    const shape=JSON.stringify(definition?.parameters??[]);
    const sameShader=value===this.shaderId;
    if(sameShader&&shape===this.shaderShape)return;
    this.shaderId=value;this.shaderShape=shape;
    this.shaderColors=[];
    const attached=new Map();
    for(const input of [...this.inputList]){
      if(!input.name.startsWith('param:'))continue;
      const child=input.connection?.targetBlock();
      if(child&&sameShader)attached.set(input.name,child.isShadow()
        ? {shadow:input.connection.getShadowState(true)}
        : {connection:child.outputConnection});
      this.removeInput(input.name);
    }
    for(const parameter of declared){
      const keys=parameterNames(parameter);
      if(parameter.color&&keys.length>=3){
        const label=parameter.name==='tint'?'Tint':parameter.name.replaceAll('_',' ');
        const field=new ShaderColorField(this,keys,label+' color');
        this.shaderColors.push(field);
        this.appendDummyInput('param:'+parameter.name+':color').appendField(label).appendField(field);
      }
      for(const [index,key] of keys.entries()){
        const input=this.appendValueInput(key).setCheck('WaffleValue');
        input.appendField(labelFor(value,parameter,index));
        const previous=attached.get(key);
        const fallback=parameter.defaults?.[index];
        if(fallback!==undefined)input.connection.setShadowState(defaultShadow(fallback));
        if(previous?.shadow)input.connection.setShadowState(previous.shadow);
        if(previous?.connection)input.connection.connect(previous.connection);
      }
    }
    this.refreshShaderColors();
    this.setTooltip('Edit a number or plug in an expression. Color pickers set literal RGB channels; color channels and alpha run from 0 to 1.');
  },
  refreshShaderColors(){this.shaderColors?.forEach(field=>field.refresh());},
  saveExtraState(){return {shader:this.getFieldValue('shader')};},
  loadExtraState(state){this.configureShader(state.shader);}
  };
}

export function encodeShaderPipeline(block, registry, encodeValue=slot) {
  const first=block.passes.reduceRight((next,pass)=>{
    const inputs={};
    for(const parameter of parameters(registry?.[pass.shader])){
      parameterNames(parameter).forEach((key,index)=>{
        const value=pass.parameters?.[parameter.name]?.[index];
        if(value!==undefined){
          const encoded=encodeValue(value);
          if(parameter.color&&encoded.shadow?.type==='waffle_whole')encoded.shadow.type='waffle_integer';
          inputs[key]=encoded;
        }
      });
    }
    return {type:'waffle_shader_pass',fields:{shader:pass.shader},extraState:{shader:pass.shader},inputs,
      ...(next?{next:{block:next}}:{})};
  },null);
  return first?{passes:{block:first}}:{};
}

export function decodeShaderPipeline(block, registry) {
  const passes=[];
  for(let pass=block.getInputTargetBlock('passes');pass;pass=pass.getNextBlock()){
    const shader=pass.getFieldValue('shader');
    const values=Object.create(null);
    for(const parameter of parameters(registry?.[shader])){
      const children=parameterNames(parameter).map(key=>pass.getInputTargetBlock(key));
      const inputs=children.map((child,index)=>child?readValue(child):parameter.defaults?.[index]??0);
      if(children.some((child,index)=>child&&(!child.isShadow()||
        (inputs[index]?.real??inputs[index])!==parameter.defaults?.[index])))values[parameter.name]=inputs;
    }
    passes.push({shader,parameters:values});
  }
  return {op:block.type.slice(7),passes};
}
