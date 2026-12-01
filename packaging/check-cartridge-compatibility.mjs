import assert from 'node:assert/strict';
import {readFile} from 'node:fs/promises';
import {generateKeyPairSync,sign} from 'node:crypto';
import {inflateRawSync} from 'node:zlib';
import {compileProject} from '../src/compiler.mjs';
import {pack} from '../src/pack.mjs';
import {HEADER_SIZE,SIGNATURE_SIZE} from '../src/cartridge.mjs';
import {Runtime,initSync} from '../web-built/runtime/runtime.js';

initSync({module:await readFile('web-built/runtime/runtime_bg.wasm')});
const duck=new URL('../examples/climb-ducky-climb/download/Climb-Ducky-Climb.waffle',import.meta.url);
const old=Runtime.from_cartridge(await readFile(duck));
old.advance_buttons(0,1);
old.free();

const demo=await compileProject('demo');
const modern=Buffer.from(pack(demo));
const card=modern.readUInt32LE(14),simulation=modern.readUInt32LE(6);
const first=HEADER_SIZE+card,last=first+simulation;
const header=Buffer.from(modern.subarray(0,14));
header[5]=2;
const media=modern.subarray(last,-SIGNATURE_SIZE);
const payload=Buffer.concat([header,modern.subarray(first,last),modern.readUInt32LE(18)?inflateRawSync(media):media]);
const {publicKey,privateKey}=generateKeyPairSync('ed25519');
const publicBytes=publicKey.export({format:'der',type:'spki'}).subarray(-32);
const v2=Runtime.from_cartridge(Buffer.concat([payload,publicBytes,sign(null,payload,privateKey)]));
v2.advance_buttons(0,1);
v2.free();

const future=process.argv[2]?await readFile(process.argv[2]):pack({...demo,runtimeAbi:65535});
assert.throws(()=>Runtime.from_cartridge(future),error=>/Update GameWaffle Player: this cartridge requires runtime ABI 65535/.test(String(error)));
const after=Runtime.from_cartridge(modern);
after.advance_buttons(0,1);
after.free();
console.log('Passed older cartridges, legacy v2 container, and recovery after a future-ABI rejection');
