import {readFile,writeFile} from 'node:fs/promises';
import {pathToFileURL} from 'node:url';
import {deflateSync} from 'node:zlib';
import JSON5 from 'json5';

const integer=(value,min,max,name)=>{
  if(!Number.isInteger(value)||value<min||value>max)throw Error(`${name} must be ${min}–${max}`);
  return value;
};
function string(value,label){
  const bytes=Buffer.from(typeof value==='string'?value:'');
  if(!bytes.length||bytes.length>255)throw Error(`${label} needs a name of 1–255 bytes`);
  const length=Buffer.alloc(2);
  length.writeUInt16LE(bytes.length);
  return Buffer.concat([length,bytes]);
}
function chunk(type,bytes){
  const header=Buffer.alloc(6);
  header.writeUInt32LE(bytes.length+6);
  header.writeUInt16LE(type,4);
  return Buffer.concat([header,bytes]);
}
function frame(duration,chunks){
  const header=Buffer.alloc(16);
  header.writeUInt32LE(16+chunks.reduce((total,bytes)=>total+bytes.length,0));
  header.writeUInt16LE(0xf1fa,4);
  header.writeUInt16LE(chunks.length,6);
  header.writeUInt16LE(duration,8);
  return Buffer.concat([header,...chunks]);
}
const directions={forward:0,reverse:1,ping_pong:2,ping_pong_reverse:3};
function tagChunk(tags,frames){
  if(!Array.isArray(tags)||tags.length>128)throw Error('Use up to 128 animation tags');
  const header=Buffer.alloc(10);
  header.writeUInt16LE(tags.length);
  const used=new Set();
  const data=tags.map(({name,from=1,to=frames,direction='forward',repeat=0})=>{
    if(used.has(name)||!Object.hasOwn(directions,direction))throw Error(`Invalid or duplicate animation tag ${name}`);
    used.add(name);
    const tag=Buffer.alloc(17);
    tag.writeUInt16LE(integer(from,1,frames,`${name} first frame`)-1);
    tag.writeUInt16LE(integer(to,from,frames,`${name} last frame`)-1,2);
    tag[4]=directions[direction];
    tag.writeUInt16LE(integer(repeat,0,65535,`${name} repeats`),5);
    return Buffer.concat([tag,string(name,'Animation tag')]);
  });
  return chunk(0x2018,Buffer.concat([header,...data]));
}
function cel(rows,palette,width,height,layer,index,name){
  if(!Array.isArray(rows)||rows.length!==height)throw Error(`Frame ${index}, ${name}: expected ${height} rows`);
  const pixels=Buffer.alloc(width*height*4);
  for(const [y,row] of rows.entries()){
    if(typeof row!=='string'||row.length!==width)throw Error(`Frame ${index}, ${name}, row ${y+1}: expected ${width} pixels`);
    for(let x=0;x<width;x++){
      const char=row[x];
      if(char==='.')continue;
      const color=palette.get(char);
      if(!color)throw Error(`Frame ${index}, ${name}, row ${y+1}, column ${x+1}: unknown pixel ${JSON.stringify(char)}`);
      color.copy(pixels,(y*width+x)*4);
    }
  }
  const head=Buffer.alloc(20);
  head.writeUInt16LE(layer);
  head[6]=255;
  head.writeUInt16LE(2,7);
  head.writeUInt16LE(width,16);
  head.writeUInt16LE(height,18);
  return chunk(0x2005,Buffer.concat([head,deflateSync(pixels)]));
}

export function compilePixelArt({width,height,palette={},layers=['Art'],frames,tags=[]}){
  integer(width,1,512,'Width');integer(height,1,512,'Height');
  if(!Array.isArray(layers)||!layers.length||layers.length>16||new Set(layers).size!==layers.length)
    throw Error('Provide 1–16 unique layer names in back-to-front order');
  if(!Array.isArray(frames)||!frames.length||frames.length>256||width*height*frames.length*layers.length>16*1024*1024)
    throw Error('Use 1–256 frames and at most 16 million pixels across all frame layers');
  const colors=new Map(Object.entries(palette).map(([key,value])=>{
    if(!/^[!-~]$/.test(key)||key==='.'||typeof value!=='string'||!/^#[0-9a-f]{6}(?:[0-9a-f]{2})?$/i.test(value))
      throw Error('Map a single printable character other than . to #RRGGBB or #RRGGBBAA');
    return [key,Buffer.from(value.slice(1)+(value.length===7?'ff':''),'hex')];
  }));
  const definitions=layers.map(name=>{
    const layer=Buffer.alloc(16);
    layer.writeUInt16LE(3);
    layer[12]=255;
    return chunk(0x2004,Buffer.concat([layer,string(name,'Layer')]));
  });
  if(tags.length)definitions.push(tagChunk(tags,frames.length));
  const data=frames.map(({ms=100,pixels,art},index)=>{
    if(pixels&&layers.length!==1)throw Error('Use art with named layers in a layered frame');
    const source=art??(pixels?{[layers[0]]:pixels}:{});
    if(Object.keys(source).some(name=>!layers.includes(name)))throw Error(`Frame ${index+1}: unknown layer`);
    const chunks=layers.flatMap((name,layer)=>Object.hasOwn(source,name)
      ?[cel(source[name],colors,width,height,layer,index+1,name)]:[]);
    return frame(integer(ms,1,65535,'Frame duration'),index===0?[...definitions,...chunks]:chunks);
  });
  const header=Buffer.alloc(128);
  header.writeUInt32LE(128+data.reduce((total,bytes)=>total+bytes.length,0));
  header.writeUInt16LE(0xa5e0,4);
  header.writeUInt16LE(data.length,6);
  header.writeUInt16LE(width,8);
  header.writeUInt16LE(height,10);
  header.writeUInt16LE(32,12);
  header.writeUInt32LE(1,14);
  header[34]=header[35]=1;
  return Buffer.concat([header,...data]);
}

if(process.argv[1]&&import.meta.url===pathToFileURL(process.argv[1]).href){
  const [input,output]=process.argv.slice(2);
  try{
    if(!input||!output||!output.toLowerCase().endsWith('.aseprite'))throw Error('Usage: npm run pixel-art -- sprite.pixel.json5 sprite.aseprite');
    const bytes=compilePixelArt(JSON5.parse(await readFile(input,'utf8')));
    await writeFile(output,bytes);
    console.log(`Wrote ${output} (${bytes.length} bytes)`);
  }catch(error){console.error(error.message);process.exitCode=1;}
}
