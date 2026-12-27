import * as Blockly from 'blockly/core';
import { SearchDropdown } from './block-picker.js';
import { argumentInput, slot, readValue } from './logic-blocks.js';

const editIcon="data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='16' height='16' viewBox='0 0 16 16'%3E%3Cpath fill='none' stroke='white' stroke-linecap='round' stroke-width='1.5' d='M8 3v10M3 8h10'/%3E%3C/svg%3E";
const typedDefaults={integer:0,real:{real:0},boolean:false,string:''};
const shapes=new Blockly.zelos.ConstantProvider().SHAPES;
const parameterShapes={integer:shapes.ROUND,real:shapes.ROUND,boolean:shapes.HEXAGONAL,string:shapes.SQUARE};
export const definitionBlock=block=>block?.type==='waffle_proc'||block?.type==='waffle_fn';
export const callBlock=block=>block?.type==='waffle_call'||block?.type==='waffle_function_call';
export function routineParameters(routine){
  return (routine.params??[]).map((name,index)=>({name,type:routine.paramTypes?.[index]??'integer'}));
}
export function routineSignature(parameters){
  const paramTypes=parameters.map(param=>param.type);
  return {params:parameters.map(param=>param.name),...(paramTypes.some(type=>type!=='integer')?{paramTypes}:{})};
}
export function enclosingRoutine(block){
  for(let current=block;current;current=current.getParent?.())if(definitionBlock(current))return current;
}
export function callArguments(block){
  return block.parameters.map(({type},index)=>{
    const child=block.getInputTargetBlock(argumentInput(index));
    return child?readValue(child):typedDefaults[type]??0;
  });
}

class ParameterChip extends Blockly.FieldLabel {
  constructor({name,type}){
    super(name);
    this.parameterType=type;
    this.setTooltip('Drag '+name+' into the routine · '+type);
  }
  initView(){
    super.initView();
    const group=this.getSvgRoot();
    group.removeAttribute('aria-hidden');
    group.setAttribute('role','button');
    group.setAttribute('tabindex','0');
    group.setAttribute('aria-label','Drag parameter '+this.getValue()+' ('+this.parameterType+')');
    group.classList.add('waffle-parameter-chip');
    group.dataset.parameterType=this.parameterType;
    this.chip=Blockly.utils.dom.createSvgElement('path',{fill:this.getSourceBlock().style.colourSecondary,stroke:'#ffffff65'},null);
    group.insertBefore(this.chip,group.firstChild);
    group.style.cursor='grab';
    group.addEventListener('keydown',event=>{
      const definition=this.getSourceBlock();
      if(!['Enter',' '].includes(event.key)||event.repeat||definition.isInFlyout||definition.workspace.isReadOnly())return;
      event.preventDefault();event.stopPropagation();
      const box=group.getBoundingClientRect();
      const block=this.copyAt(box.left,box.bottom+24);
      block.select();
    });
  }
  updateSize_(){
    super.updateSize_(10);
    const {width:w,height:h}=this.size_;
    const r=h/2;
    const path=this.parameterType==='boolean'? 'M'+r+' 0H'+(w-r)+'L'+w+' '+r+' '+(w-r)+' '+h+'H'+r+'L0 '+r+'Z':
      this.parameterType==='string'? 'M0 0H'+w+'V'+h+'H0Z':
        'M'+r+' 0H'+(w-r)+'A'+r+' '+r+' 0 0 1 '+(w-r)+' '+h+'H'+r+'A'+r+' '+r+' 0 0 1 '+r+' 0Z';
    this.chip?.setAttribute('d',path);
  }
  copyAt(x,y){
    const workspace=this.getSourceBlock().workspace;
    const point=Blockly.utils.svgMath.screenToWsCoordinates(workspace,new Blockly.utils.Coordinate(x,y));
    return Blockly.serialization.blocks.append({type:'waffle_param',x:point.x,y:point.y,
      fields:{name:this.getValue()},extraState:{type:this.parameterType}},workspace);
  }
  onMouseDown_(start){
    const definition=this.getSourceBlock();
    const workspace=definition?.workspace;
    if(!workspace||workspace.isReadOnly()||definition.isInFlyout||Blockly.browserEvents.isRightButton(start)||start.button!==0)return;
    start.preventDefault();start.stopPropagation();
    this.pendingDrag?.abort();
    const pending=this.pendingDrag=new AbortController();
    const {signal}=pending;
    const box=this.getSvgRoot().getBoundingClientRect();
    const stop=event=>{if(event.pointerId===start.pointerId)pending.abort();};
    window.addEventListener('pointerup',stop,{capture:true,signal});
    window.addEventListener('pointercancel',stop,{capture:true,signal});
    window.addEventListener('blur',()=>pending.abort(),{signal});
    window.addEventListener('pointermove',move=>{
      if(move.pointerId!==start.pointerId||Math.hypot(move.clientX-start.clientX,move.clientY-start.clientY)<6)return;
      pending.abort();
      if(definition.isDeadOrDying())return;
      const gesture=workspace.getGesture(start);
      if(!gesture)return;
      const previous=Blockly.Events.getGroup();
      Blockly.Events.setGroup(true);
      try{
        const block=this.copyAt(box.left,box.top);
        gesture.handleBlockStart(start,block);
        gesture.handleWsStart(start,workspace);
        gesture.handleMove(move);
      }finally{
        if(!gesture.isDragging())Blockly.Events.setGroup(previous);
      }
    },{capture:true,signal});
  }
  dispose(){
    this.pendingDrag?.abort();
    super.dispose();
  }
}

export function registerRoutineBlocks(registry){
  for(const [kind,isFunction] of [['waffle_proc',false],['waffle_fn',true]]){
    Blockly.Blocks[kind]={init(){
      this.parameters=[];
      this.setStyle('routines');
      this.appendDummyInput('heading')
        .appendField(isFunction?'Function':'Define')
        .appendField(new Blockly.FieldLabelSerializable(isFunction?'function':'procedure'),'name')
        .appendField(new Blockly.FieldImage(editIcon,16,16,'Edit name and parameters',()=>{
          if(!this.isInFlyout)registry(this).editRoutine(this);
        }));
      if(isFunction)this.appendValueInput('result').setCheck('WaffleValue').appendField('return');
      else this.setNextStatement(true,'waffle');
      this.setInputsInline(false);
      this.setTooltip('Drag a parameter into this routine. Use + to edit the routine signature.');
      this.updateSignature=parameters=>{
        for(let i=0;i<Math.ceil(this.parameters.length/3);i++)this.removeInput('signature'+i);
        this.parameters=parameters;
        for(let i=0;i<parameters.length;i+=3){
          const key='signature'+i/3,input=this.appendDummyInput(key);
          for(const param of parameters.slice(i,i+3))input.appendField(new ParameterChip(param));
          if(isFunction)this.moveInputBefore(key,'result');
        }
      };
      this.saveExtraState=()=>({parameters:this.parameters});
      this.loadExtraState=state=>this.updateSignature(state.parameters??[]);
      this.updateSignature([]);
    }};
  }

  for(const [kind,isFunction] of [['waffle_call',false],['waffle_function_call',true]]){
    Blockly.Blocks[kind]={init(){
      this.parameters=[];
      this.rememberedName='';
      this.unresolvedArguments=false;
      this.setStyle('routines');
      if(isFunction)this.setOutput(true,'WaffleValue');
      else{this.setPreviousStatement(true,'waffle');this.setNextStatement(true,'waffle');}
      const selected=new SearchDropdown(()=>{
        const options=registry(this).routineNames?.(isFunction)??[];
        const current=this.getField('name')?.getValue()||this.rememberedName;
        const available=[...options];
        if(current&&!available.includes(current))available.push(current);
        return available.length?available.map(name=>[name,name]):[[isFunction?'Choose a function':'Choose a procedure','']];
      });
      selected.maxDisplayLength=24;
      this.appendDummyInput('heading').appendField(isFunction?'Result of':'Call').appendField(selected,'name');
      this.setInputsInline(false);
      this.updateArguments=(parameters,rename=new Map(),byPosition=false)=>{
        if(!rename.size&&JSON.stringify(parameters)===JSON.stringify(this.parameters))return;
        const connections=new Map(),shadows=new Map();
        this.parameters.forEach(({name,type},index)=>{
          const input=this.getInput(argumentInput(index));
          const connection=input?.connection.targetConnection;
          if(connection){
            const target=connection.getSourceBlock();
            const key=byPosition?parameters[index]?.name:rename.get(name)??name;
            if(target.isShadow())shadows.set(key,{type,block:Blockly.serialization.blocks.save(target,{saveIds:false})});
            else{
              input.connection.setShadowState(null);
              input.connection.disconnect();
              connections.set(key,connection);
            }
          }
          this.removeInput(argumentInput(index));
        });
        this.parameters=parameters;
        parameters.forEach(({name,type},index)=>{
          const input=this.appendValueInput(argumentInput(index)).setCheck('WaffleValue').appendField(name);
          const shadow=shadows.get(name);
          input.connection.setShadowState(shadow&&(byPosition||shadow.type===type)?shadow.block:slot(typedDefaults[type]??0).shadow);
          const connection=connections.get(name);
          if(connection)input.connection.connect(connection);
        });
      };
      // Imported signatures can arrive after the call's arguments have been loaded.
      this.resolveArguments=parameters=>{
        const byPosition=this.unresolvedArguments;
        this.unresolvedArguments=false;
        this.updateArguments(parameters,new Map(),byPosition);
      };
      this.saveExtraState=()=>({name:this.getFieldValue('name'),parameters:this.parameters,
        ...(this.unresolvedArguments?{unresolved:true}:{})});
      this.loadExtraState=state=>{
        this.rememberedName=state.name??'';
        this.updateArguments(state.parameters??[]);
        this.unresolvedArguments=state.unresolved===true;
      };
      selected.setValidator(name=>{
        if(!this.editingSignature){
          const parameters=registry(this).signature?.(name,isFunction);
          if(parameters){
            if(name!==this.getFieldValue('name')&&name!==this.rememberedName)this.unresolvedArguments=false;
            this.resolveArguments(parameters);
          }
        }
        return name;
      });
      const initial=selected.getValue();
      if(initial)this.updateArguments(registry(this).signature?.(initial,isFunction)??[]);
    }};
  }

  Blockly.Blocks.waffle_param={init(){
    this.setStyle('routines');
    const nameInput=this.appendDummyInput();
    nameInput.appendField('Local','localLabel');
    nameInput.appendField(new Blockly.FieldTextInput('value'),'name');
    this.setOutput(true,'WaffleValue');
    this.setParameterType=type=>{
      if(this.parameterType===type)return;
      if(Boolean(this.parameterType)!==Boolean(type)){
        const name=this.getFieldValue('name');
        nameInput.removeField('name');
        if(type)nameInput.removeField('localLabel');
        else nameInput.appendField('Local','localLabel');
        nameInput.appendField(type?new Blockly.FieldLabelSerializable(name):new Blockly.FieldTextInput(name),'name');
      }
      this.parameterType=type;
      this.setOutputShape(parameterShapes[type]??null);
      this.getSvgRoot()?.setAttribute('data-parameter-type',type??'');
    };
    this.saveExtraState=()=>this.parameterType?{type:this.parameterType}:null;
    this.loadExtraState=state=>this.setParameterType(state?.type);
    this.setTooltip('Read a parameter or a stack local in the current scope.');
  }};
}
