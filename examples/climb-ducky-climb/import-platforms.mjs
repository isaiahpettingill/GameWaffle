import {readFile,writeFile} from 'node:fs/promises';
import {join} from 'node:path';
import {compilePixelArt} from '../../src/pixel-art.mjs';

export async function importPlatforms(upstream){
  const read=path=>readFile(join(upstream,path),'utf8');
  const [header,source,video]=await Promise.all([read('art/assets.h'),read('art/sprites.c'),read('src/video.c')]);
  const tiles=source.match(/sprite_tiles\[\]\s*=\s*\{([^}]+)\}/)[1].match(/\d+/g).map(Number);
  const palettes=[...video.match(/obj_pals\[\]\s*=\s*\{([^}]+)\}/)[1].matchAll(/RGB\((\d+),\s*(\d+),\s*(\d+)\)/g)];
  const groups=['rock','ice','crack','move','camp'];
  const palette={},frames=[],tags=[];
  const tile=name=>Number(header.match(new RegExp(`^#define TILE_${name} (\\d+)$`,'m'))?.[1]);
  const symbols='123456789ABCDEFGHJKLMNPQ';
  for(let pal=2;pal<=7;pal++)for(let shade=1;shade<=3;shade++){
    palette[symbols[(pal-2)*3+shade-1]]='#'+palettes[pal*4+shade].slice(1)
      .map(value=>Math.round(+value*255/31).toString(16).padStart(2,'0')).join('');
  }
  const width=56,height=28;
  frames.push({pixels:Array(height).fill('.'.repeat(width))});
  tags.push({name:'hidden',from:1,to:1});
  function char(number,pal,x,y){
    const offset=number*16+y*2,bit=7-x;
    const shade=(tiles[offset]>>bit&1)+2*(tiles[offset+1]>>bit&1);
    return shade?symbols[(pal-2)*3+shade-1]:'.';
  }
  for(const [kind,name] of groups.entries())for(const broken of [false,true]){
    for(let count=3;count<=7;count++)for(let parity=0;parity<2;parity++){
      const left=(width-count*8)/2,base=tile((broken?'gone':name)+'l');
      const pixels=Array.from({length:height},(_,y)=>Array.from({length:width},(_,x)=>{
        const along=x-left;
        if(kind===4&&x>=left+3&&x<left+11&&y<16){
          const flag=char(tile('flag'),6,x-left-3,y);
          if(flag!=='.')return flag;
        }
        if(y<12||along<0||along>=count*8)return '.';
        const k=along>>3,variant=k===0?0:k+1===count?4:(k+parity)&1?2:6;
        return char(base+variant,kind+2,along&7,y-12);
      }).join(''));
      frames.push({pixels});
      tags.push({name:`${name}_${Number(broken)}_${count}_${parity}`,from:frames.length,to:frames.length});
    }
  }
  const dispatch=['# Generated from the original Game Boy ledge tile names by import-platforms.mjs.',
    'proc pose(kind, broken: boolean, width, parity)'];
  for(const [kind,name] of groups.entries()){
    dispatch.push(`  ${kind?'elif':'if'} kind == ${kind}`);
    for(const broken of [0,1]){
      dispatch.push(`    ${broken?'else':'if'}${broken?'':' not broken'}`);
      for(let count=3;count<=7;count++){
        dispatch.push(`      ${count===3?'if':'elif'} width == ${count}`,'        if parity == 0',
          `          animate("${name}_${broken}_${count}_0")`,'        else',`          animate("${name}_${broken}_${count}_1")`,'        end');
      }
      dispatch.push('      end');
    }
    dispatch.push('    end');
  }
  dispatch.push('  end','end','');
  const bytes=compilePixelArt({width,height,palette,frames,tags});
  await writeFile(new URL('assets/sprites/platforms.aseprite',import.meta.url),bytes);
  await writeFile(new URL('scripts/modules/platform_art.ws',import.meta.url),dispatch.join('\n'));
}
