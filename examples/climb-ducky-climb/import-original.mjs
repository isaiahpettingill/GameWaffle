// Regenerate the art, audio, and Timed course from the upstream game (0BSD).
import {readFile,writeFile,mkdir} from 'node:fs/promises';
import {join} from 'node:path';
import {fileURLToPath} from 'node:url';
import {PNG} from 'pngjs';
import {importPlatforms} from './import-platforms.mjs';
import {addHiddenDuckFrame} from './import-duck.mjs';
import {encode} from 'qoa-format';

const upstream=process.argv[2];
if(!upstream)throw Error('Pass the path to retro_games/everest-little-wings');
const project=fileURLToPath(new URL('.',import.meta.url));
const output=(name,bytes)=>writeFile(join(project,name),bytes);
const read=path=>readFile(join(upstream,path),'utf8');
const values=(source,name)=>source.match(new RegExp(`\\b${name}\\[\\]\\s*=\\s*\\{([^}]+)\\}`))[1]
  .match(/0x[0-9a-f]+|[0-9]+/gi).map(Number);
await Promise.all(['assets/sprites','assets/audio'].map(path=>mkdir(join(project,path),{recursive:true})));
await output('assets/sprites/duck.aseprite',addHiddenDuckFrame(await readFile(join(upstream,'art/duck.aseprite'))));
await importPlatforms(upstream);

function scene(source,name,palette){
  const [tiles,map,attrs]=['tiles','map','attr'].map(suffix=>values(source,`${name}_${suffix}`));
  const image=new PNG({width:160,height:map.length/20*8});
  for(const [i,number] of map.entries())for(let dy=0;dy<8;dy++)for(let dx=0;dx<8;dx++){
    const attr=attrs[i], bit=attr&32?dx:7-dx, row=number*16+(attr&64?7-dy:dy)*2;
    const shade=(tiles[row]>>bit&1)+(tiles[row+1]>>bit&1)*2;
    const color=palette[(attr&7)*4+shade];
    const pixel=(i%20*8+dx+(Math.floor(i/20)*8+dy)*160)*4;
    for(let c=0;c<3;c++)image.data[pixel+c]=Math.round((color>>5*c&31)*255/31);
    image.data[pixel+3]=255;
  }
  return PNG.sync.write(image);
}
for(const [name,path] of [['cover','title'],['ending','summit']]){
  const source=await read(`art/${name}.c`);
  await output(`assets/sprites/${path}.png`,scene(source,name,values(source,name+'_pals')));
}
const mountain=await read('art/scene0.c'), sky=values(await read('art/sky.c'),'sky_palettes');
for(let i=0;i<8;i++)await output(`assets/sprites/sky-${i}.png`,scene(mountain,'scene0',sky.slice(i*512,i*512+32)));

const rate=22050;
function qoa(samples){
  return encode({sampleRate:rate,channelData:[Float32Array.from(samples,sample=>sample/32768)]});
}
function pulse(samples,length,frequency,volume,duty=.5){
  for(let i=0;i<length;i++){
    const envelope=Math.min(1,i/32,(length-i)/110);
    samples.push(frequency?volume*envelope*((i*frequency/rate)%1<duty?1:-1):0);
  }
}
const audio=await read('src/audio.c'), tuning=values(audio,'notes'), tempos=values(audio,'tempos');
for(const [speed,label] of [[1,'music'],[1.2,'music-hard'],[1.33,'music-high']]){
  const samples=[];
  for(const [i,name] of ['bear','ducks','soldier'].entries()){
    for(const note of values(audio,name).filter(Boolean)){
      const length=Math.round(rate*(note>>4)*tempos[i]/60/speed);
      pulse(samples,length,131072/(2048-tuning[note&15]),1500,.25);
    }
    pulse(samples,Math.round(rate*22/60/speed),0,0);
  }
  await output(`assets/audio/${label}.qoa`,qoa(samples));
}
for(const [name,frequencies] of Object.entries({jump:[230,400,520],flap:[500,725],tumble:[165,116,80],camp:[524,659,784],summit:[392,494,587,784]})){
  const samples=[];
  for(const frequency of frequencies)pulse(samples,Math.round(rate*(name==='summit'?.10:.04)),frequency,3700,.4);
  await output(`assets/audio/${name}.qoa`,qoa(samples));
}

const course=await read('art/course.inc');
const rows=[...course.matchAll(/\{(\d+,\d+,\d+,\d+,\d+,\d+)\}/g)].map(match=>match[1].replaceAll(',',' '));
const sections=[];
for(let i=0;i<rows.length;i+=14){
  const name='section_'+(i/14+1);
  sections.push({name,text:JSON.stringify(rows.slice(i,i+14).join('\n')+'\n')});
}
await output('scripts/modules/course.ws',[
  '# Altitude, left pixel, width in tiles, kind, phase, icicle (one ledge per row).',
  '# Kinds: 0 rock, 1 ice, 2 shale, 3 glider, 4 camp.',
  ...sections.map(({name,text})=>`const ${name} = ${text}`),'',
  'def timed_route()',`  return ${sections.map(({name})=>'const.'+name).join(' + ')}`,'end','',
].join('\n'));
