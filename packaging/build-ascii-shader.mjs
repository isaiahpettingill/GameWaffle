import {readFileSync,writeFileSync} from 'node:fs';
import {execFileSync} from 'node:child_process';
import {fileURLToPath} from 'node:url';

const font=readFileSync(new URL('../asset-codec/data/cp437-8x8.bin',import.meta.url));
const source=fileURLToPath(new URL('../src/shaders/ascii.frag',import.meta.url));
const binary=fileURLToPath(new URL('../src/shaders/ascii.spv',import.meta.url));
const glyphs=[46,58,0xb0,43,0xb1,0xb2].flatMap(code=>
  [0,4].map(row=>'0x'+font.readUInt32LE(code*8+row).toString(16).padStart(8,'0')+'u'));
const shader=readFileSync(source,'utf8').replace(
  /(?<=uint\[12\]\()[^)]*/,
  '\n    '+glyphs.join(', ')+'\n',
);
writeFileSync(source,shader);
execFileSync('glslangValidator',['-V','-o',binary,source],{stdio:'inherit'});
