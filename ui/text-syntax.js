// Text-mode syntax is a reversible view of .ws files. The project compiler and
// Blockly still consume the same WaffleScript, including its comments and layout.
const commandNames={velocity:'set_velocity',entity_velocity:'set_entity_velocity',force:'apply_force',impulse:'apply_impulse',
  animate:'play_animation',animate_once:'play_animation_once',flip_sprite_x:'flip_sprite_horizontally',flip_sprite_y:'flip_sprite_vertically',
  sound:'play_sound',room:'go_to_room',chase:'chase_nearest_player'};
const scopeNames={local:'entity_integer',local_real:'entity_real',local_bool:'entity_boolean',local_string:'entity_string',
  global:'game_integer',global_real:'game_real',global_bool:'game_boolean',global_string:'game_string',flag:'game_flag',
  static:'script_integer',static_real:'script_real',static_bool:'script_boolean',static_string:'script_string'};
const inverse=names=>Object.fromEntries(Object.entries(names).map(([key,name])=>[name,key]));
const legacyCommands=inverse(commandNames),legacyScopes=inverse(scopeNames);
export const codeName=name=>Object.hasOwn(commandNames,name)?commandNames[name]:name;
export const waffleScope=name=>Object.hasOwn(legacyScopes,name)?legacyScopes[name]:name;

export const codeMask=line=>line.replace(/"(?:\\.|[^"\\])*"?|`(?:\\.|[^`\\])*`?|#.*/g,token=>
  (token.startsWith('#')?' ':'_').repeat(token.length));
const header=/^(?:(?:on|proc|def|if|elif|while|for|object)\s|repeat\s|(?:else|init_properties|apply_shaders|apply_background_shaders)$)/;
const branch=/^\s*(?:elif\s|else(?=\s|\{|$))/;
const parens={'(':')','[':']'};
const delimiters={...parens,'{':'}'};
const updateDelimiters=(stack,token,open)=>{
  if(Object.hasOwn(open,token))stack.push(open[token]);
  else if(token===stack.at(-1))stack.pop();
};

// Keep physical offsets for diagnostics, but recognize a multiline header as one line.
export function logicalCodeLines(source){
  const logical=[],continuation=[];
  let rawParts=[],maskParts=[],first=1;
  for(const [index,raw] of source.split('\n').entries()){
    const mask=codeMask(raw);
    rawParts.push(raw);maskParts.push(mask);
    for(const token of mask.matchAll(/[()[\]]/g))updateDelimiters(continuation,token[0],parens);
    if(!continuation.length){
      logical.push({raw:rawParts.join('\n'),mask:maskParts.join('\n'),first});
      rawParts=[];maskParts=[];first=index+2;
    }
  }
  if(rawParts.length)logical.push({raw:rawParts.join('\n'),mask:maskParts.join('\n'),first});
  return logical;
}

function translate(source,show){
  const edits=[], stack=[];
  const lines=logicalCodeLines(source);
  let nextCode='';
  for(let i=lines.length-1;i>=0;i--){
    lines[i].next=nextCode;
    if(lines[i].mask.trim())nextCode=lines[i].mask;
  }
  const routines=new Set(lines.flatMap(({mask})=>/^\s*(?:def|proc)\s+(\w+)\s*\(/.exec(mask)?.[1]??[]));
  let offset=0;
  for(const {raw,mask,next} of lines){
    const start=offset;offset+=raw.length+1;
    const edit=(a,b,text)=>edits.push({from:start+a,to:start+b,text});
    const indent=mask.search(/\S/);
    if(indent===-1)continue;
    const end=mask.trimEnd().length;
    let line=mask.slice(indent,end);
    if(show){
      if(line==='end')edit(indent,end,'}');
      else if(header.test(line)&&!line.endsWith('{')){
        const then=/\s+then$/.exec(line);
        if(then&&/^(?:if|elif)\s/.test(line))edit(indent+then.index,end,' {');
        else edit(end,end,' {');
        if(branch.test(line))edit(indent,indent,'} ');
      }
    }else{
      let first=indent;
      if(line.startsWith('}')){
        const kind=stack.pop();
        const after=line.slice(1).trimStart();
        if(kind==='block'){
          if(branch.test(after)){
            first=end-after.length;
            edit(indent,first,'');
            line=after;
          }else if(!after){
            edit(indent,indent+1,branch.test(next)?'':'end');
          }
        }
      }
      if(line.endsWith('{')){
        const prefix=line.slice(0,-1).trimEnd();
        if(header.test(prefix)){
          stack.push('block');
          edit(end-line.length+prefix.length,end,/^(?:if|elif)\s/.test(prefix)&&!/\bthen$/.test(prefix)?' then':'');
        }else stack.push('native'); // match arms and enum members already use braces.
      }
    }
    const importWord=(show?/^use(?=\s+\w)/:/^import(?=\s+\w)/).exec(line);
    if(importWord)edit(indent,indent+importWord[0].length,show?'import':'use');
    if(show){
      const change=/^change\s+(\w+\s*\.\s*\w+)([ \t]+by[ \t]+)/.exec(line);
      if(change){
        edit(indent,indent+change[0].indexOf(change[1]),'');
        const end=indent+change[0].length;
        edit(end-change[2].length,end,' += ');
      }
    }else{
      const change=/^(\w+)\s*\.\s*\w+([ \t]*\+=[ \t]*)/.exec(line);
      if(change && (Object.hasOwn(legacyScopes,change[1])||Object.hasOwn(scopeNames,change[1]))){
        const end=indent+change[0].length;
        edit(indent,indent,'change ');
        edit(end-change[2].length,end,' by ');
      }
    }
    const commands=show?commandNames:legacyCommands,scopes=show?scopeNames:legacyScopes;
    for(const token of mask.matchAll(/[A-Za-z_]\w*/g)){
      const name=token[0],at=token.index,after=at+name.length;
      if(raw.slice(at,after)!==name||/\.\s*$/.test(mask.slice(0,at)))continue;
      const tail=mask.slice(after),property=/^\s*\.\s*\w+/.exec(tail);
      if(/^\s*\(/.test(tail)&&Object.hasOwn(commands,name)&&!routines.has(name)&&!routines.has(commands[name]))
        edit(at,after,commands[name]);
      else if(property&&!/^\s*\(/.test(tail.slice(property[0].length))&&Object.hasOwn(scopes,name))
        edit(at,after,scopes[name]);
    }
  }
  edits.sort((a,b)=>a.from-b.from||a.to-b.to);
  let result='',pos=0;
  const mapped=[];
  for(const {from,to,text} of edits){
    if(from<pos)continue;
    result+=source.slice(pos,from);
    mapped.push({at:result.length,end:result.length+text.length,from,to});
    result+=text;pos=to;
  }
  result+=source.slice(pos);
  return {source:result,originalPosition(position){
    let shift=0;
    for(const {at,end,from,to} of mapped){
      if(position<at)break;
      if(position<end)return Math.min(to,from+position-at);
      shift=to-end;
    }
    return position+shift;
  }};
}

export const toTextSyntax=source=>translate(source,true).source;
export const toWaffleSyntax=source=>translate(source,false);

export const defaultLineLength=100;
const bracketTokens=/[()[\]{}]/g;
function wrapPoint(mask,stack,width){
  const nesting=stack.slice();
  const preferred=[],fallback=[];
  // Delimiters, commas and whitespace before existing operators are safe breaks.
  for(const token of mask.matchAll(/[()[\]{},]|[ \t]+(?=(?:and\b|or\b|[+\-*/%<>=&|^])\s)/g)){
    const raw=token[0],at=token.index,inside=()=>nesting.includes(')')||nesting.includes(']');
    if(inside()&&at>0&&!/^\s*$/.test(mask.slice(0,at))){
      if(raw===',')preferred.push(at+1);
      else if(/^\s/.test(raw))preferred.push(at);
      else if(raw===')'||raw===']')fallback.push(at);
    }
    updateDelimiters(nesting,raw,delimiters);
    if(raw==='('||raw==='[')fallback.push(at+1);
  }
  const useful=points=>points.filter(at=>at>0&&at<mask.trimEnd().length&&mask.slice(0,at).trim()&&mask.slice(at).trim());
  const common=useful(preferred),other=useful(fallback);
  // Use a nearby argument/operator break before splitting at a delimiter.
  const best=common.findLast(at=>at<=width);
  return best&&best>=width/2?best:Math.max(best??0,other.findLast(at=>at<=width)??0)||null;
}

export function formatTextSource(source,maxLineLength=defaultLineLength){
  const lines=toTextSyntax(toWaffleSyntax(source).source).split('\n');
  const stack=[],result=[];
  let blank=false;
  for(const raw of lines){
    let line=raw.trim();
    if(!line){blank=result.length>0;continue;}
    if(blank&&result.length&&!/^[)\]}]/.test(line))result.push('');
    blank=false;
    while(line){
      const mask=codeMask(line),leading=/^(?:[)\]}][ \t]*)+/.exec(mask)?.[0].match(/[)\]}]/g).length??0;
      const indent='  '.repeat(Math.max(0,stack.length-leading));
      const width=maxLineLength-indent.length;
      const cut=line.length>width?wrapPoint(mask,stack,width):null;
      const text=cut?line.slice(0,cut).trimEnd():line;
      result.push(indent+text);
      for(const bracket of codeMask(text).matchAll(bracketTokens))updateDelimiters(stack,bracket[0],delimiters);
      line=cut?line.slice(cut).trimStart():'';
    }
  }
  return result.length?result.join('\n')+'\n':'';
}
