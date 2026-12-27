import {execFile} from 'node:child_process';
import {mkdtemp, readFile, rm, stat, writeFile} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {promisify} from 'node:util';

const run=promisify(execFile);
const limit=32*1024*1024;

// Keep the original MP3 if FFmpeg isn't installed.
export async function mp3ToOpus(data){
  const dir=await mkdtemp(join(tmpdir(),'gamewaffle-mp3-'));
  try{
    const input=join(dir,'input.mp3'), output=join(dir,'output.opus');
    await writeFile(input,data);
    try{
      await run('ffmpeg',['-nostdin','-loglevel','error','-f','mp3','-i',input,
        '-map','0:a:0','-map_metadata','-1','-c:a','libopus','-fs',String(limit+1),output]);
    }catch(error){
      if(error.code==='ENOENT')return null;
      throw Error("FFmpeg couldn't convert the MP3 to Opus",{cause:error});
    }
    if((await stat(output)).size>limit)throw Error('The converted Opus file exceeds 32 MiB');
    return await readFile(output);
  }finally{
    await rm(dir,{recursive:true,force:true});
  }
}
