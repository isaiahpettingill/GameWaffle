import {readFile,writeFile} from 'node:fs/promises';
import {parseV3} from './source.mjs';
const [input,output]=process.argv.slice(2);
const job=JSON.parse(await readFile(input,'utf8'));
await writeFile(output,JSON.stringify(parseV3(job.source,{moduleName:job.moduleName,metadata:job.metadata??undefined})));
