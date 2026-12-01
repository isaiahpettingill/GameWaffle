import * as Blockly from 'blockly/core';
import {minus,plus} from './conditional-block.js';
import {slot} from './logic-blocks.js';
import {parseMatchPatterns} from '../src/wafflescript.mjs';

export const matchArmBody=id=>'arm_body_'+id;
export const matchArmPattern=id=>'arm_pattern_'+id;

Blockly.Blocks.waffle_match={init(){
  this.armIds=[];
  this.setStyle('control');
  this.setPreviousStatement(true,'waffle');
  this.setNextStatement(true,'waffle');
  this.setInputsInline(false);
  this.setTooltip('Evaluate one value, then run the first matching arm. Separate alternatives with |. Use _ as the final fallback.');
  this.appendValueInput('subject').setCheck('WaffleValue').appendField('match')
    .appendField(new Blockly.FieldImage(plus,15,15,'Add match arm',()=>{
      if(this.isInFlyout)return;
      const ids=[...this.armIds], id=Math.max(0,...ids)+1;
      const fallback=ids.findIndex(arm=>this.getFieldValue(matchArmPattern(arm))?.trim()==='_');
      ids.splice(fallback===-1?ids.length:fallback,0,id);
      mutate(ids);
    })).connection.setShadowState(slot(0).shadow);

  this.saveExtraState=()=>({arms:[...this.armIds]});
  this.loadExtraState=({arms=[],patterns={}})=>{
    for(const id of this.armIds){
      if(arms.includes(id))continue;
      const input=this.getInput(matchArmBody(id));
      if(input.connection.isConnected())input.connection.disconnect();
      this.removeInput(input.name);
    }
    for(const id of arms){
      const body=matchArmBody(id);
      if(!this.getInput(body)){
        const pattern=new Blockly.FieldTextInput(patterns[id]??String(id-1),value=>{
          try{parseMatchPatterns(value);return value;}catch{return null;}
        });
        this.appendStatementInput(body).setCheck('waffle').appendField(pattern,matchArmPattern(id)).appendField('=>')
          .appendField(new Blockly.FieldImage(minus,15,15,'Remove match arm',()=>{
            if(!this.isInFlyout&&this.armIds.length>1)mutate(this.armIds.filter(arm=>arm!==id));
          }));
      }
      this.moveInputBefore(body,null);
    }
    this.armIds=[...arms];
  };
  const state=()=>JSON.stringify({...this.saveExtraState(),patterns:Object.fromEntries(this.armIds.map(id=>
    [id,this.getFieldValue(matchArmPattern(id))]))});
  const mutate=arms=>{
    const old=state(), group=Blockly.Events.getGroup();
    if(!group)Blockly.Events.setGroup(true);
    try{
      this.loadExtraState({arms});
      Blockly.Events.fire(new Blockly.Events.BlockChange(this,'mutation',null,old,state()));
    }finally{if(!group)Blockly.Events.setGroup(false);}
  };
  this.loadExtraState({arms:[1,2],patterns:{1:'0',2:'_'}});
}};
