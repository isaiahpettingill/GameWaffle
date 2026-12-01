import * as Blockly from 'blockly/core';
import {readValue,slot} from './logic-blocks.js';

const parameterNames = parameter => Array.from({length:parameter.lanes},(_,index)=>
  'param:'+parameter.name+':'+index);

const parameters = definition => definition?.parameters.filter(parameter=>!parameter.automatic&&!parameter.hidden)??[];
const presetLabels={
  strength:'Strength (%)', speed:'Speed (×)', direction:'Direction (°)',
  spacing:'Spacing (px)', radius:'Radius (%)',
};
const labelFor=(shader,parameter,lane)=>{
  if(shader.startsWith('preset:')){
    if(parameter.name==='tint')return ['Tint red (0–1)','Green','Blue'][lane];
    if(Object.hasOwn(presetLabels,parameter.name))return presetLabels[parameter.name];
  }
  return parameter.name+(parameter.lanes===1?'':' '+['X','Y','Z','W'][lane]);
};
const defaultShadow=value=>({type:'waffle_integer',fields:{value}});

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
  },
  configureShader(value){
    const definition=registry(this).shaders?.[value], declared=parameters(definition);
    const shape=JSON.stringify(definition?.parameters??[]);
    const sameShader=value===this.shaderId;
    if(sameShader&&shape===this.shaderShape)return;
    this.shaderId=value;this.shaderShape=shape;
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
      for(const [index,key] of parameterNames(parameter).entries()){
        const input=this.appendValueInput(key).setCheck('WaffleValue');
        input.appendField(labelFor(value,parameter,index));
        const previous=attached.get(key);
        const fallback=parameter.defaults?.[index];
        if(fallback!==undefined)input.connection.setShadowState(defaultShadow(fallback));
        if(previous?.shadow)input.connection.setShadowState(previous.shadow);
        if(previous?.connection)input.connection.connect(previous.connection);
      }
    }
    this.setTooltip('Use the starting values, edit a number, or plug in an expression. Wind direction is 0° right and 90° down. Speed 1× is normal. Tint channels run from 0 to 1.');
  },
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
        if(value!==undefined)inputs[key]=encodeValue(value);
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
