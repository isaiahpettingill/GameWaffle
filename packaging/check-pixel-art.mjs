import assert from 'node:assert/strict';
import {readFile} from 'node:fs/promises';
import JSON5 from 'json5';
import {compilePixelArt} from '../src/pixel-art.mjs';
import {readAseprite} from '../src/ase.mjs';

const sample=JSON5.parse(await readFile('examples/climb-ducky-climb/ledge.pixel.json5','utf8'));
const ledge=readAseprite(compilePixelArt(sample));
assert.deepEqual([ledge.width,ledge.height,ledge.tags[0].name],[16,8,'Ice ledge']);
assert.deepEqual([...ledge.frames[0].rgba.subarray(0,4)],[216,251,255,255]);
const config={width:2,height:2,palette:{A:'#112233',B:'#556677'},layers:['Base','Overlay'],frames:[
  {ms:90,art:{Base:['AA','AA'],Overlay:['.B','..']}},
  {ms:140,art:{Base:['AA','AA'],Overlay:['..','B.']}},
],tags:[{name:'blink',from:1,to:2,direction:'ping_pong',repeat:3}]};
const bytes=compilePixelArt(config), ase=readAseprite(bytes);
assert.deepEqual(compilePixelArt(config),bytes);
assert.equal(ase.frames[0].duration,90);
assert.equal(ase.frames[1].duration,140);
assert.deepEqual([...ase.frames[0].rgba], [17,34,51,255,85,102,119,255,17,34,51,255,17,34,51,255]);
assert.deepEqual(ase.tags,[{name:'blink',from:0,to:1,direction:2,repeat:3}]);
assert.throws(()=>compilePixelArt({...config,tags:[],frames:[{art:{Base:['AA','Ax']}}]}),/Frame 1, Base, row 2, column 2: unknown pixel/);
console.log('Passed text pixel art export: palette, transparency, layers, frames, tags, and diagnostics');
