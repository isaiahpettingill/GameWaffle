import {readFile,writeFile} from 'node:fs/promises';
import {generateKeyPairSync,sign} from 'node:crypto';
import {HEADER_SIZE,SIGNATURE_SIZE,encodeCbor} from '../src/cartridge.mjs';

const [input,output]=process.argv.slice(2);
const cart=await readFile(input);
const header=Buffer.from(cart.subarray(0,HEADER_SIZE));
if(header[5]!==3)throw Error('Expected a version 3 demo cartridge');
const rest=cart.subarray(HEADER_SIZE+header.readUInt32LE(14),-SIGNATURE_SIZE);
const card=encodeCbor({name:'Future ABI Test',runtimeAbi:65535});
header.writeUInt32LE(card.length,14);
const payload=Buffer.concat([header,card,rest]);
const {publicKey,privateKey}=generateKeyPairSync('ed25519');
const key=publicKey.export({format:'der',type:'spki'}).subarray(-32);
await writeFile(output,Buffer.concat([payload,key,sign(null,payload,privateKey)]));
