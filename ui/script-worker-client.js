// Independent queues prevent a long semantic validation from delaying a
// project load, recovery write, or thumbnail decode.
const lanes=new Map();
const compilerActions=new Set(['validate','format','document','normalize','match-source']);
let sequence=0;
function start(lane){
  const worker=new Worker(new URL('./script-worker.js',import.meta.url),{type:'module'});
  const pending=new Map();
  const client={worker,pending};
  worker.onmessage=({data:{id,result,error}})=>{
    const task=pending.get(id);if(!task)return;
    pending.delete(id);
    if(error)task.reject(Object.assign(Error(error.message),error));else task.resolve(result);
  };
  const fail=()=>{
    worker.terminate();
    if(lanes.get(lane)===client)lanes.delete(lane);
    for(const task of pending.values())task.reject(Error('Editor worker stopped. Try again.'));
    pending.clear();
  };
  worker.onerror=fail;worker.onmessageerror=fail;
  return client;
}
export function scriptJob(action,args,transfer=[]){
  return new Promise((resolve,reject)=>{
    const lane=compilerActions.has(action)?'compiler':'data';
    let client=lanes.get(lane);
    if(!client){client=start(lane);lanes.set(lane,client);}
    const {worker,pending}=client,id=++sequence;
    pending.set(id,{resolve,reject});
    try{
      // Svelte proxies cannot cross a structured-clone boundary; callers with
      // large reactive objects pass a state snapshot rather than stringify here.
      try{worker.postMessage({id,action,args:{...args,base:location.href}},transfer);}
      catch(error){
        if(error.name!=='DataCloneError'||transfer.length)throw error;
        const plain=JSON.parse(JSON.stringify(args));
        worker.postMessage({id,action,args:{...plain,base:location.href}});
      }
    }catch(error){pending.delete(id);reject(error);}
  });
}
