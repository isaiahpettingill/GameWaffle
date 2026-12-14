import * as Blockly from 'blockly/core';

export class SearchDropdown extends Blockly.FieldDropdown {
  static fromJson(options) {
    // Older scripts and scripts shared between rooms can reference assets
    // outside the current picker. Keep the stored value intact when loading.
    let field;
    field=new SearchDropdown(()=>{
      const choices=options.options();
      const selected=field?.loadingValue??field?.getValue();
      return typeof selected==='string'&&!choices.some(([,value])=>value===selected)
        ? [...choices,[selected||'None',selected]] : choices;
    });
    field.maxDisplayLength=24;
    field.create=options.create;
    field.edit=options.edit;
    field.resourcePreview=options.resourcePreview;
    field.allowValue=options.allowValue;
    return field;
  }

  doClassValidation_(value){
    if(this.allowValue?.(value)){
      // Undo may restore a name that no other block currently uses.
      const previous=this.loadingValue;
      this.loadingValue=value;
      try{this.getOptions(false);}
      finally{this.loadingValue=previous;}
    }
    return super.doClassValidation_(value);
  }

  loadState(state){
    this.loadingValue=state;
    try{super.loadState(state);}
    finally{this.loadingValue=undefined;}
  }

  showEditor_() {
    const dropdown=Blockly.DropDownDiv;
    dropdown.hideWithoutAnimation();
    dropdown.clearContent();
    const content=dropdown.getContentDiv();
    const picker=document.createElement('div');
    const resources=Boolean(this.resourcePreview);
    picker.className=resources?'block-field-picker block-field-picker--resources':'block-field-picker';
    if(resources){
      const field=this.getSvgRoot()?.getBoundingClientRect();
      const workspace=this.getSourceBlock()?.workspace.getInjectionDiv?.()?.getBoundingClientRect();
      if(field&&workspace){
        const above=field.top-Math.max(0,workspace.top);
        const below=Math.min(window.innerHeight,workspace.bottom)-field.bottom;
        picker.style.setProperty('--resource-picker-height',`${Math.max(112,Math.max(above,below)-16)}px`);
        picker.style.setProperty('--resource-picker-width',`${Math.max(0,workspace.width-20)}px`);
      }
    }
    const search=document.createElement('input');
    search.type='search';
    search.placeholder=resources?'Search resources':'Search options';
    search.setAttribute('aria-label',search.placeholder);
    const list=document.createElement('div');
    list.className='block-field-options';
    picker.append(search,list);
    content.append(picker);

    const actions=resources?document.createElement('div'):picker;
    if(resources){
      actions.className='block-resource-actions';
      picker.append(actions);
    }
    const create=this.create?.();
    let createButton;
    if(create){
      createButton=document.createElement('button');
      createButton.type='button';
      createButton.className='block-field-create';
      createButton.textContent=create.label;
      createButton.onclick=()=>{
        const query=search.value.trim();
        dropdown.hideWithoutAnimation();
        create.open(query,value=>{
          if(this.getSourceBlock()?.isDeadOrDying()!==false)return;
          this.loadState(value);
        });
      };
      actions.append(createButton);
    }
    const edit=this.edit?.(this.getValue());
    if(edit){
      const button=document.createElement('button');
      button.type='button';
      button.className='block-field-create';
      button.textContent=edit.label;
      button.onclick=()=>{dropdown.hideWithoutAnimation();edit.open();};
      actions.append(button);
    }
    const normalize=text=>(resources?text.replace(/[\s_]+/g,' '):text).trim().toLocaleLowerCase();
    const options=this.getOptions(false).flatMap(([label,value])=>{
      if(typeof label!=='string'||(create&&value===''))return [];
      const preview=this.resourcePreview?.(value);
      return [{label,value,preview,match:normalize(typeof preview==='string'?`${label} ${preview}`:label)}];
    });
    const choose=value=>{
      this.setValue(value);
      dropdown.hideWithoutAnimation();
    };
    const draw=()=>{
      const term=normalize(search.value);
      const words=resources&&term?term.split(' '):[term];
      const results=document.createDocumentFragment();
      for(const {label,value,preview,match} of options){
        if(!words.every(word=>match.includes(word)))continue;
        const button=document.createElement('button');
        button.type='button';
        if(resources){
          const key=document.createElement('span');
          key.textContent=label;
          button.append(key);
          button.title=label;
          button.setAttribute('aria-label',label);
          if(typeof preview==='string'&&preview.trim()){
            const snippet=document.createElement('small');
            snippet.textContent=preview.trim().replace(/\s+/g,' ');
            button.append(snippet);
          }
        }else button.textContent=label;
        button.setAttribute('aria-pressed',String(value===this.getValue()));
        button.onclick=()=>choose(value);
        results.append(button);
      }
      if(!results.childNodes.length&&(term||!create)){
        const empty=document.createElement('small');
        empty.textContent='No matches';
        results.append(empty);
      }
      list.replaceChildren(results);
      list.scrollTop=0;
    };
    search.addEventListener('input',draw);
    picker.addEventListener('keydown',event=>{
      if(event.key==='Escape'){
        event.preventDefault();
        dropdown.hideWithoutAnimation();
      }else if(event.key==='ArrowDown'||event.key==='ArrowUp'){
        const choices=[search,...picker.querySelectorAll('button')];
        const step=event.key==='ArrowDown'?1:-1;
        choices[(choices.indexOf(document.activeElement)+step+choices.length)%choices.length].focus();
        event.preventDefault();
      }else if(event.key==='Enter' && event.target===search){
        (list.querySelector('button')??createButton)?.click();
        event.preventDefault();
      }
      event.stopPropagation();
    });
    draw();
    dropdown.setColour('#232435','#51536d');
    dropdown.showPositionedByField(this);
    if(resources){
      const selected=list.querySelector('[aria-pressed="true"]');
      if(selected){
        const row=selected.getBoundingClientRect(), frame=list.getBoundingClientRect();
        if(row.bottom>frame.bottom)list.scrollTop+=row.bottom-frame.bottom;
      }
    }
    search.focus({preventScroll:true});
  }
}

Blockly.fieldRegistry.register('field_search_dropdown',SearchDropdown);

class ScriptTextField extends Blockly.FieldTextInput {
  static fromJson(options){
    const field=new ScriptTextField(options.text);
    field.editText=options.editText;
    return field;
  }
  getDisplayText_(){
    const text=this.getValue().replace(/\r?\n/g,' ↵ ');
    return (text.length>32?text.slice(0,31)+'…':text).replace(/ /g,'\u00a0')||'\u00a0';
  }
  bindEvents_(){
    super.bindEvents_();
    if(this.editText)this.getClickTarget_()?.addEventListener('dblclick',event=>this.showEditor(event));
  }
  showEditor_(event){
    if(!this.editText)return super.showEditor_(event);
    if(event instanceof MouseEvent&&event.type!=='dblclick')return;
    this.editText(this.getValue(),value=>{
      if(this.getSourceBlock()?.isDeadOrDying()===false)this.setValue(value);
    });
  }
}

Blockly.fieldRegistry.register('field_waffle_text',ScriptTextField);

export class ColorPicker extends Blockly.FieldTextInput {
  static fromJson(options){return new ColorPicker(options.text);}
  initView(){
    super.initView();
    this.swatch=Blockly.utils.dom.createSvgElement('rect',{
      class:'block-color-swatch',width:12,height:12,rx:2,
      'aria-hidden':'true','pointer-events':'none',
    },this.getSvgRoot());
  }
  updateSize_(margin){
    super.updateSize_(margin);
    if(!this.swatch||!this.textElement_)return;
    const offset=Number(this.textElement_.getAttribute('x'));
    const rtl=this.getSourceBlock()?.RTL;
    this.size_.width+=18;
    if(!rtl)this.textElement_.setAttribute('x',String(offset+18));
    this.swatch.setAttribute('x',String(rtl?this.size_.width-offset-12:offset));
    this.swatch.setAttribute('y',String((this.size_.height-12)/2));
    const color=this.getValue();
    this.swatch.style.fill=/^#[0-9a-f]{6}$/i.test(color)?color:'none';
    this.positionBorderRect_();
  }
  showEditor_(){
    const dropdown=Blockly.DropDownDiv;
    dropdown.hideWithoutAnimation();
    dropdown.clearContent();
    const input=document.createElement('input');
    input.type='color';
    input.className='block-color-input';
    input.value=this.getValue();
    input.setAttribute('aria-label',this.colorLabel??'Choose color');
    input.addEventListener('input',()=>this.applyColor(input.value));
    input.addEventListener('keydown',event=>{
      if(event.key==='Escape')dropdown.hideWithoutAnimation();
      event.stopPropagation();
    });
    dropdown.getContentDiv().append(input);
    dropdown.setColour('#232435','#51536d');
    dropdown.showPositionedByField(this);
    input.focus();
  }
  applyColor(value){this.setValue(value);}
}

Blockly.fieldRegistry.register('field_color_picker',ColorPicker);
