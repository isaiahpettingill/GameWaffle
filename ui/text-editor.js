import {propertyAliases,validateCollections} from '../src/collections.mjs';
import {EditorState,EditorSelection,StateEffect,StateField,Transaction,Annotation,countColumn} from '@codemirror/state';
import {EditorView,keymap,lineNumbers,highlightActiveLine,highlightActiveLineGutter,drawSelection,Decoration,WidgetType,ViewPlugin,hoverTooltip} from '@codemirror/view';
import {history,historyKeymap,defaultKeymap,indentWithTab,isolateHistory} from '@codemirror/commands';
import {linter,lintGutter,lintKeymap,forceLinting} from '@codemirror/lint';
import {StreamLanguage,syntaxHighlighting,HighlightStyle,bracketMatching,indentOnInput,getIndentation,foldGutter,foldService} from '@codemirror/language';
import {autocompletion,closeBrackets,closeBracketsKeymap} from '@codemirror/autocomplete';
import {search,searchKeymap,highlightSelectionMatches} from '@codemirror/search';
import {Tag,tags} from '@lezer/highlight';
import {compileScript} from '../src/script.mjs';
import {parseScript,formatScript,locations} from '../src/wafflescript.mjs';
import {resourceTables} from '../src/resource-tables.mjs';
import {groups} from './block-groups.js';
import {categoryColor,codeGroups,paletteRows,snippetDragType,statementDragType} from './code-palette.js';
import {codeMask,toWaffleSyntax,formatTextSource} from './text-syntax.js';
import {quotedIdentifierAt,identifierRename,normalizeIdentifiers} from './text-identifiers.js';
import {helpToken,symbolHelp,routineStart} from './text-help.js';

const groupTags=Object.fromEntries(Object.keys(groups).map(key=>[key,Tag.define()]));
const quotedNameTag=Tag.define(tags.variableName);
const bracketColors=['#f9e2af','#cba6f7','#89dceb','#a6e3a1'];
const bracketTags=Object.fromEntries(bracketColors.map((_,index)=>['pair'+index,Tag.define(tags.bracket)]));
const colorToken=name=>{
  const key=codeGroups.get(name)??(name.startsWith('text.')?'text':name.startsWith('action.')||name.startsWith('pressed.')||name.startsWith('released.')?'input':null);
  return Object.hasOwn(groupTags,key)?key:null;
};
const language=StreamLanguage.define({
  tokenTable:{...groupTags,...bracketTags,quotedName:quotedNameTag},
  startState:()=>({pairs:[]}),copyState:state=>({pairs:[...state.pairs]}),
  indent:(state,after,context)=>{
    const closing=/^(?:\s*[)\]}])+/.exec(after)?.[0].match(/[)\]}]/g).length??0;
    return Math.max(0,state.pairs.length-closing)*context.unit;
  },
  languageData:{indentOnInput:/^\s*[)\]}]$/,commentTokens:{line:'#'}},
  token(stream,state){
  if(stream.eatSpace())return null;
  if(stream.match(/#.*/))return 'comment';
  if(stream.match(/"(?:\\.|[^"\\])*"?/))return 'string';
  if(stream.match(/`(?:\\.|[^`\\])*`?/))return 'quotedName';
  if(stream.match(/\d+(?:\.\d+)?(?:[eE][+-]?\d+)?/))return 'number';
  const bracket=stream.eat(/[()\[\]{}]/);
  if(bracket){
    const closes={'(':')','[':']','{':'}'};
    if(closes[bracket]){
      const level=state.pairs.length;
      state.pairs.push(closes[bracket]);
      return 'pair'+level%bracketColors.length;
    }
    if(state.pairs.at(-1)===bracket)state.pairs.pop();
    return 'pair'+state.pairs.length%bracketColors.length;
  }
  if(stream.match(/(?:on|init_properties|property)\b/))return 'events';
  if(stream.match(/(?:if|elif|then|else|while|for|each|from|to|step|repeat|return|break|continue)\b/))return 'control';
  if(stream.match(/(?:proc|def|use|import)\b/))return 'routines';
  if(stream.match(/(?:change|by|let|const)\b/))return 'variables';
  if(stream.match(/(?:not|and|or)\b/))return 'operators';
  if(stream.match(/(?:end|input|menu|resource)\b/))return 'keyword';
  if(stream.match(/(?:true|false|none)\b/))return 'atom';
  const identifier=stream.match(/[a-zA-Z_]\w*(?:\.[a-zA-Z_]\w*)?/);
  if(identifier)return colorToken(identifier[0])??(stream.match(/^\s*\(/,false)?'variableName.function':'variableName');
  if(stream.match(/[=+/*%<>!-]+/))return 'operator';
  stream.next();return null;
}});
const mochaSyntax=HighlightStyle.define([
  ...Object.entries(groupTags).map(([key,tag])=>({tag,color:categoryColor(key)})),
  ...Object.values(bracketTags).map((tag,index)=>({tag,color:bracketColors[index]})),
  {tag:quotedNameTag,class:'gw-quoted-name'},
  {tag:tags.keyword,color:'#cba6f7'},
  {tag:tags.atom,color:'#f9e2af'},
  {tag:tags.string,color:'#a6e3a1'},
  {tag:tags.number,color:'#fab387'},
  {tag:tags.variableName,color:'#cdd6f4'},
  {tag:tags.function(tags.variableName),color:'#89b4fa'},
  {tag:tags.operator,color:'#89dceb'},
  {tag:tags.comment,color:'#a6adc8',fontStyle:'italic'},
]);
const mochaEditor=EditorView.theme({
  '&':{height:'100%',background:'#1e1e2e',color:'#cdd6f4'},
  '.cm-scroller':{overflow:'auto'},
  '.cm-content':{caretColor:'#f5e0dc'},
  '.cm-cursor, .cm-dropCursor':{borderLeftColor:'#f5e0dc'},
  '.cm-gutters':{backgroundColor:'#181825',color:'#a6adc8',borderRightColor:'#45475a'},
  '.cm-activeLine, .cm-activeLineGutter':{backgroundColor:'#313244'},
  '&.cm-focused > .cm-scroller > .cm-selectionLayer .cm-selectionBackground, .cm-selectionBackground':{backgroundColor:'#45475a'},
  '.cm-tooltip':{backgroundColor:'#181825',color:'#cdd6f4',borderColor:'#45475a'},
  '.cm-lintRange-error':{textDecoration:'underline wavy #f38ba8',backgroundImage:'none'},
  '.gw-quoted-name':{color:'#cdd6f4',backgroundColor:'#3b3655',borderRadius:'3px',boxShadow:'inset 0 -1px #9b84c4'},
  '.gw-doc-comment .cm-line, .gw-doc-comment span':{color:'#89b5a8'},
  '.gw-doc-comment':{borderLeft:'2px solid #89b5a8'},
  '.gw-symbol-help':{padding:'.4rem .55rem',maxWidth:'min(28rem, 85vw)'},
  '.gw-symbol-help code':{whiteSpace:'pre-wrap',overflowWrap:'anywhere'},
  '.gw-symbol-help p':{whiteSpace:'pre-wrap',margin:'.3rem 0 0',color:'#bac2de'},
  '.cm-matchingBracket':{outline:'1px solid #89dceb',backgroundColor:'#45475a',borderRadius:'2px'},
  '.cm-nonmatchingBracket':{outline:'1px solid #f38ba8',backgroundColor:'#513749'},
  '.cm-line':{position:'relative'},
  '.gw-indent::before':{content:'""',position:'absolute',left:'2px',top:0,bottom:0,width:'var(--gw-indent)',pointerEvents:'none',
    background:'repeating-linear-gradient(to right,#626882 0 1px,transparent 1px 2ch)',maskImage:'repeating-linear-gradient(to bottom,#000 0 3px,transparent 3px 6px)'},
  '.gw-drop-before::after, .gw-drop-after::after':{content:'""',position:'absolute',left:'var(--gw-drop-indent, 0ch)',right:'4px',borderTop:'2px solid #89dceb',pointerEvents:'none',zIndex:2},
  '.gw-drop-before::after':{top:0},'.gw-drop-after::after':{bottom:0},
  '.gw-drop-inline':{borderLeft:'2px solid #89dceb',marginRight:'-2px',pointerEvents:'none'},
},{dark:true});

export async function validateText(source,moduleName,registry){
  const canonical=toWaffleSyntax(source);
  const remap=err=>{
    for(const key of ['from','to'])if(Number.isInteger(err[key]))err[key]=canonical.originalPosition(err[key]);
    return err;
  };
  let unit;
  try{unit=parseScript(canonical.source);}catch(err){throw remap(err);}
  if(moduleName && Object.keys(unit.events).length){
    const from=source.search(/^\s*on\s/m);
    throw Object.assign(Error('Modules can contain procedures and functions only'),{from:Math.max(0,from)});
  }
  let modules={};
  if(unit.imports.length){
    const res=await fetch('./api/modules',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({imports:unit.imports,moduleName})});
    modules=await res.json();if(!res.ok)throw Error(modules.error);
  }
  try{
    let references=registry;
    if(registry?.gameScript){
      const {locale,tables}=resourceTables(registry.localization,unit.declarations?.resources);
      references={...registry,collections:validateCollections(unit.collections),
        propertyAliases:propertyAliases(unit.declarations?.globals,unit.declarations?.flags,registry.items),
        controls:{...registry.controls,...unit.declarations?.controls},menus:{...registry.menus,...unit.declarations?.menus},
        events:{...registry.events,...unit.declarations?.events},flags:{...registry.flags,...unit.declarations?.flags},text:tables[locale]??{}};
    }
    compileScript(unit,modules,undefined,moduleName?{...references,moduleScript:true,staticOwner:'module:'+moduleName}:references);
  }catch(err){Object.assign(err,locations.get(err.node));throw remap(err);}
  return {...unit,source:canonical.source};
}
const folding=foldService.of((state,from,to)=>{
  if(!codeMask(state.sliceDoc(from,to)).trimEnd().endsWith('{'))return null;
  let depth=1;
  for(let n=state.doc.lineAt(from).number+1;n<=state.doc.lines;n++){
    const line=state.doc.line(n);
    for(const brace of codeMask(line.text).matchAll(/[{}]/g)){
      if(brace[0]==='{')depth++;
      else if(--depth===0)return line.from>to?{from:to,to:line.from+brace.index}:null;
    }
  }
  return null;
});

const indentGuides=ViewPlugin.fromClass(class {
  constructor(view){this.decorations=this.build(view);}
  update(update){if(update.docChanged||update.viewportChanged)this.decorations=this.build(update.view);}
  build(view){
    const ranges=new Map(),doc=view.state.doc;
    let docUntil=0,commentUntil=0;
    for(const {from,to} of view.visibleRanges)for(let n=doc.lineAt(from).number;n<=doc.lineAt(to).number;n++){
      const line=doc.line(n),width=countColumn(line.text.match(/^[ \t]*/)[0],view.state.tabSize);
      if(n>commentUntil&&/^\s*#(?!@)/.test(line.text)){
        let after=n+1;
        while(after<=doc.lines&&/^\s*#(?!@)/.test(doc.line(after).text))after++;
        commentUntil=after-1;
        if(after<=doc.lines&&routineStart(doc.line(after).text))docUntil=after-1;
      }
      const style=[width>=2?'gw-indent':'',docUntil>=n?'gw-doc-comment':''].filter(Boolean).join(' ');
      if(style)ranges.set(line.from,Decoration.line({attributes:{class:style,style:`--gw-indent:${width}ch`}}).range(line.from));
    }
    return Decoration.set([...ranges.values()],true);
  }
},{decorations:plugin=>plugin.decorations});

class DropCaret extends WidgetType {
  toDOM(){const marker=document.createElement('span');marker.className='gw-drop-inline';marker.setAttribute('aria-hidden','true');return marker;}
}
const showDrop=StateEffect.define(),fromDisk=Annotation.define();
const dropMarker=StateField.define({
  create:()=>Decoration.none,
  update(value,tr){
    for(const effect of tr.effects)if(effect.is(showDrop)){
      const marker=effect.value;
      if(!marker)return Decoration.none;
      const spec=marker.edge?Decoration.line({attributes:{class:'gw-drop-'+marker.edge,style:`--gw-drop-indent:${marker.indent}ch`}}):
        Decoration.widget({widget:new DropCaret(),side:1});
      return Decoration.set([spec.range(marker.pos)]);
    }
    return tr.docChanged?Decoration.none:value;
  },
  provide:field=>EditorView.decorations.from(field),
});

function statementPlacement(state,pos){
  const line=state.doc.lineAt(pos);
  let indent=line.text.match(/^\s*/)[0];
  if(!line.text.trim()){
    indent=' '.repeat(getIndentation(state,line.from)??indent.length);
    return {line,indent,from:line.from,to:line.to,prefix:'',suffix:'',edge:'before'};
  }
  if(/^\s*}/.test(line.text))return {line,indent:indent+'  ',from:line.from,to:line.from,prefix:'',suffix:'\n',edge:'before'};
  if(codeMask(line.text).trimEnd().endsWith('{'))indent+='  ';
  return {line,indent,from:line.to,to:line.to,prefix:'\n',suffix:'',edge:'after'};
}

function insertSnippet(view,{code,statement},pos=view.state.selection.main.head){
  const {state}=view;
  const selection=state.selection.main;
  let from=pos,to=pos,text=code,caret;
  if(!statement){
    if(pos===selection.head){from=selection.from;to=selection.to;}
  }else{
    const placement=statementPlacement(state,pos);
    const {indent,prefix,suffix}=placement;
    ({from,to}=placement);
    text=prefix+code.split('\n').map(line=>indent+line).join('\n')+suffix;
    const gap=text.indexOf('\n',prefix.length);
    if(gap>=0&&code.includes('\n'))caret=from+gap+1+indent.length+2;
  }
  view.dispatch({changes:{from,to,insert:text},effects:showDrop.of(null),selection:{anchor:caret??from+text.length},scrollIntoView:true,userEvent:'input'});
  view.focus();
}

const symbolTooltip=hoverTooltip((view,pos,side)=>{
  const line=view.state.doc.lineAt(pos);
  const token=helpToken(line.text,pos-line.from-(side<0?1:0));
  const info=token&&symbolHelp(view.state.doc,line.number,token);
  if(!info)return null;
  return {pos:line.from+token.start,end:line.from+token.end,above:true,create(){
    const dom=document.createElement('div'),signature=document.createElement('code');
    dom.className='gw-symbol-help';signature.textContent=info.signature;
    if(info.group)signature.style.color=categoryColor(info.group);
    dom.append(signature);
    if(info.description){const description=document.createElement('p');description.textContent=info.description;dom.append(description);}
    return {dom};
  }};
});

function identifierAt(view,pos=view.state.selection.main.head){
  const line=view.state.doc.lineAt(pos),token=quotedIdentifierAt(line.text,pos-line.from);
  return token&&{...token,from:line.from+token.from,to:line.from+token.to};
}

export function mountText(parent,source,changed,moduleName,registry,onIdentifier=()=>{},onRename=()=>{}){
  const completion=context=>{
    const token=context.matchBefore(/[a-zA-Z_]\w*(?:\.[a-zA-Z_]*\w*)?/);
    if(!token&&!context.explicit)return null;
    const refs=registry(),keys=Object.keys(refs.text??{});
    return {from:token?.from??context.pos,options:[...paletteRows(refs).filter(row=>!['if','while'].includes(row.id)).map(row=>({
      label:row.name,type:'function',detail:groups[row.group]?.name,apply:row.code,
    })),...keys.map(key=>({label:'text.'+key,type:'constant'}))],validFor:/^[\w.]*$/};
  };
  let indexedDoc,indexedToken,indexedRename,active=null,preview=null;
  function renameAt(view,token){
    if(!token)return null;
    if(indexedDoc!==view.state.doc||indexedToken!==token.from){
      indexedDoc=view.state.doc;indexedToken=token.from;
      indexedRename=identifierRename(indexedDoc.toString(),token.from,Boolean(moduleName));
    }
    return indexedRename;
  }
  function refreshIdentifier(view){
    const token=identifierAt(view);
    if(token?.from===active?.from&&token?.code===active?.code&&indexedDoc===view.state.doc)return;
    active=token&&{...token,rename:Boolean(renameAt(view,token))};
    onIdentifier(active);
  }
  function dropPreview(view,marker){
    if(marker?.pos===preview?.pos&&marker?.edge===preview?.edge)return;
    preview=marker;
    view.dispatch({effects:showDrop.of(marker)});
  }
  const view=new EditorView({parent,state:EditorState.create({doc:source,extensions:[
    lineNumbers(),history(),language,syntaxHighlighting(mochaSyntax),mochaEditor,
    highlightActiveLine(),highlightActiveLineGutter(),drawSelection(),lintGutter(),bracketMatching(),indentOnInput(),
    folding,foldGutter(),closeBrackets(),autocompletion({override:[completion]}),search(),highlightSelectionMatches(),
    indentGuides,dropMarker,symbolTooltip,
    keymap.of([{key:'F2',run(view){if(!renameAt(view,identifierAt(view)))return false;onRename();return true;}},
      indentWithTab,...closeBracketsKeymap,...defaultKeymap,...historyKeymap,...searchKeymap,...lintKeymap]),EditorView.lineWrapping,
    EditorView.mouseSelectionStyle.of((view,event)=>{
      if(event.detail!==2)return null;
      const pos=view.posAtCoords({x:event.clientX,y:event.clientY});
      const token=pos===null?null:identifierAt(view,pos);
      return token?{get:()=>EditorSelection.single(token.from,token.to),update:()=>false}:null;
    }),
    EditorView.domEventHandlers({dragover(event,view){
      if(!event.dataTransfer?.types.includes(snippetDragType))return false;
      event.preventDefault();event.dataTransfer.dropEffect='copy';
      const pos=view.posAtCoords({x:event.clientX,y:event.clientY},false);
      if(pos===null){dropPreview(view,null);return true;}
      if(event.dataTransfer.types.includes(statementDragType)){
        const place=statementPlacement(view.state,pos);
        dropPreview(view,{pos:place.line.from,edge:place.edge,indent:countColumn(place.indent,view.state.tabSize)});
      }else dropPreview(view,{pos});
      return true;
    },dragleave(event,view){
      if(!(event.relatedTarget instanceof Node)||!view.contentDOM.contains(event.relatedTarget))dropPreview(view,null);
    },drop(event,view){
      const data=event.dataTransfer?.getData(snippetDragType);
      if(!data)return false;
      event.preventDefault();
      dropPreview(view,null);
      const pos=view.posAtCoords({x:event.clientX,y:event.clientY},false)??view.state.selection.main.head;
      try{
        const snippet=JSON.parse(data);
        if(typeof snippet?.code==='string')insertSnippet(view,snippet,pos);
      }catch{/* Ignore malformed external drag data. */}
      return true;
    }}),
    EditorView.contentAttributes.of({'aria-label':'WaffleScript source',spellcheck:'false'}),
    EditorView.updateListener.of(update=>{
      if(update.docChanged&&!update.transactions.some(tr=>tr.annotation(fromDisk)))changed();
      if(update.docChanged||update.selectionSet)refreshIdentifier(update.view);
    }),
    linter(async view=>{
      const doc=view.state.doc;
      try{await validateText(doc.toString(),moduleName,registry());return [];}catch(err){
        const from=Math.min(doc.length,err.from??0);
        return [{from,to:Math.min(doc.length,err.to??doc.lineAt(from).to),severity:'error',message:err.message}];
      }
    })
  ]})});
  const clearPreview=()=>dropPreview(view,null);
  document.addEventListener('dragend',clearPreview);
  forceLinting(view);
  const apply=changes=>{
    if(changes.length)view.dispatch({changes,annotations:isolateHistory.of('full'),userEvent:'input'});
    view.focus();
  };
  return {source:()=>view.state.doc.toString(),insertSnippet:snippet=>insertSnippet(view,snippet),
    replace:source=>view.dispatch({changes:{from:0,to:view.state.doc.length,insert:source}}),
    reload(source){
      const old=view.state.doc.lineAt(view.state.selection.main.head),column=view.state.selection.main.head-old.from;
      const lines=source.split('\n'),line=Math.min(old.number,lines.length);
      const cursor=lines.slice(0,line-1).reduce((length,line)=>length+line.length+1,0)+Math.min(column,lines[line-1].length);
      view.dispatch({changes:{from:0,to:view.state.doc.length,insert:source},selection:{anchor:cursor},
        annotations:[fromDisk.of(true),Transaction.addToHistory.of(false),isolateHistory.of('full')]});
    },
    rename(name){const current=renameAt(view,identifierAt(view));if(current)apply(current.changes(name));},
    normalize:()=>apply(normalizeIdentifiers(view.state.doc.toString(),Boolean(moduleName))),
    format(lineLength){
      const source=view.state.doc.toString(),formatted=formatTextSource(source,lineLength);
      if(source===formatted)return;
      const canonical=value=>formatScript(parseScript(toWaffleSyntax(value).source));
      if(canonical(source)!==canonical(formatted))throw Error('Formatting would change the script.');
      // Replace only changed lines when possible so the cursor stays in the same code.
      const before=source.split('\n'),after=formatted.split('\n');
      const changes=before.length===after.length?before.flatMap((line,index)=>{
        if(line===after[index])return [];
        const {from,to}=view.state.doc.line(index+1);
        return [{from,to,insert:after[index]}];
      }):[{from:0,to:source.length,insert:formatted}];
      apply(changes);
    },
    selectIdentifier(){const token=identifierAt(view);if(token){view.dispatch({selection:{anchor:token.from,head:token.to}});view.focus();}},
    dispose:()=>{document.removeEventListener('dragend',clearPreview);view.destroy();},focus:()=>view.focus()};
}
