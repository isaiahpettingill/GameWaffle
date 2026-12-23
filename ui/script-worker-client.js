// One worker per editor page, shared across script selections. A failed worker
// rejects outstanding requests rather than silently running on the UI thread.
let worker,sequence=0;
const pending=new Map();
function start(){
  const next=new Worker(new URL('./script-worker.js',import.meta.url),{type:'module'});
  next.onmessage=({data:{id,result,error}})=>{
    const task=pending.get(id);if(!task)return;
    pending.delete(id);
    if(error)task.reject(Object.assign(Error(error.message),error));else task.resolve(result);
  };
  const fail=()=>{
    next.terminate();worker=undefined;
    for(const task of pending.values())task.reject(Error('Editor worker stopped. Try again.'));
    pending.clear();
  };
  next.onerror=fail;next.onmessageerror=fail;
  return next;
}
export function scriptJob(action,args,transfer=[]){
  return new Promise((resolve,reject)=>{
    worker??=start();
    const id=++sequence;
    pending.set(id,{resolve,reject});
    try{
      // Svelte reactive proxies cannot cross a structured-clone boundary.
      try{worker.postMessage({id,action,args:{...args,base:location.href}},transfer);}
      catch(error){
        if(error.name!=='DataCloneError'||transfer.length)throw error;
        const plain=JSON.parse(JSON.stringify(args));
        worker.postMessage({id,action,args:{...plain,base:location.href}});
      }
    }catch(error){pending.delete(id);reject(error);}
  });
}
