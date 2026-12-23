const databaseName='gamewaffle-studio';
let connection;

function database(){
  connection??=new Promise((resolve,reject)=>{
    const request=indexedDB.open(databaseName,1);
    request.onupgradeneeded=()=>{
      const db=request.result;
      db.createObjectStore('projects',{keyPath:'id'});
      for(const name of ['files','drafts']){
        const store=db.createObjectStore(name,{keyPath:['id','name']});
        store.createIndex('project','id');
      }
    };
    request.onsuccess=()=>{
      const db=request.result;
      db.onversionchange=()=>{db.close();connection=undefined;};
      resolve(db);
    };
    request.onerror=()=>reject(request.error);
  }).catch(error=>{connection=undefined;throw error;});
  return connection;
}

const result=request=>new Promise((resolve,reject)=>{
  request.onsuccess=()=>resolve(request.result);
  request.onerror=()=>reject(request.error);
});

function done(transaction){
  return new Promise((resolve,reject)=>{
    transaction.oncomplete=resolve;
    transaction.onabort=()=>reject(transaction.error??Error('Browser storage was interrupted.'));
  });
}

export async function projects(){
  const db=await database();
  return result(db.transaction('projects').objectStore('projects').getAll());
}

export async function projectInfo(id){
  const db=await database();
  return result(db.transaction('projects').objectStore('projects').get(id));
}

export async function markSourceFormat(id,revision){
  const db=await database();
  const tx=db.transaction('projects','readwrite'),completed=done(tx);
  const store=tx.objectStore('projects'),request=store.get(id);
  request.onsuccess=()=>{
    const project=request.result;
    if(project?.revision===revision)store.put({...project,sourceFormat:'as-sidecar-v1'});
  };
  await completed;
}

export async function manifest(id){
  const db=await database();
  const file=await result(db.transaction('files').objectStore('files').get([id,'project.json']));
  if(!file)throw Error('This project is no longer in browser storage.');
  return JSON.parse(new TextDecoder().decode(file.bytes));
}

export async function load(id){
  const db=await database();
  const transaction=db.transaction(['projects','files']);
  const [project,files]=await Promise.all([
    result(transaction.objectStore('projects').get(id)),
    result(transaction.objectStore('files').index('project').getAll(id)),
  ]);
  if(!project)throw Error('This project is no longer in browser storage.');
  return {project,files:files.map(({name,bytes})=>[name,bytes])};
}

export async function create(project,files){
  const db=await database();
  const transaction=db.transaction(['projects','files'],'readwrite');
  const completed=done(transaction);
  transaction.objectStore('projects').add(project);
  const store=transaction.objectStore('files');
  for(const [name,bytes] of files)store.add({id:project.id,name,bytes});
  await completed;
}

export async function save(id,prior,revision,files,now){
  const db=await database();
  const transaction=db.transaction(['projects','files'],'readwrite');
  const completed=done(transaction);
  const projects=transaction.objectStore('projects');
  const filesStore=transaction.objectStore('files');
  const request=projects.get(id);
  let conflict=false;
  request.onsuccess=()=>{
    const project=request.result;
    if(!project||project.revision!==prior){
      conflict=true;
      transaction.abort();
      return;
    }
    for(const [name,bytes] of files){
      if(bytes===null)filesStore.delete([id,name]);
      else filesStore.put({id,name,bytes});
      if(name==='project.json'&&bytes!==null){
        // Rust validated the manifest before returning the changes.
        const manifest=JSON.parse(new TextDecoder().decode(bytes));
        project.name=manifest.name??project.name;
        if(manifest.scriptRuntime!=='v3')delete project.sourceFormat;
      }
    }
    projects.put({...project,revision,updated:files.length?now:project.updated});
  };
  try{await completed;}
  catch(error){
    if(conflict)throw Error('This project changed in another session. Reload it before saving again.');
    if(error.name==='QuotaExceededError')throw Error('Browser storage is full. Export a backup before freeing space.');
    throw error;
  }
}

export async function remove(id){
  const db=await database();
  const transaction=db.transaction(['projects','files','drafts'],'readwrite');
  const completed=done(transaction);
  transaction.objectStore('projects').delete(id);
  for(const name of ['files','drafts']){
    const store=transaction.objectStore(name);
    const request=store.index('project').getAllKeys(id);
    request.onsuccess=()=>{for(const key of request.result)store.delete(key);};
  }
  await completed;
}

export async function recovery(id,name,method,bytes){
  const db=await database();
  const transaction=db.transaction('drafts',method==='GET'?'readonly':'readwrite');
  const store=transaction.objectStore('drafts');
  if(method==='GET')return (await result(store.get([id,name])))?.bytes??null;
  const completed=done(transaction);
  if(method==='DELETE')store.delete([id,name]);
  else store.put({id,name,bytes});
  await completed;
}

// Atomically publish both the migrated copy and the source link. If the old
// project changes in another tab while conversion runs, no copy is committed.
export async function createMigration(source,project,files){
  const db=await database();
  const transaction=db.transaction(['projects','files'],'readwrite');
  const completed=done(transaction);
  const projects=transaction.objectStore('projects');
  const request=projects.get(source.id);
  let conflict=false;
  request.onsuccess=()=>{
    const current=request.result;
    if(!current||current.revision!==source.revision||current.convertedTo!==source.convertedTo){
      conflict=true;transaction.abort();return;
    }
    projects.add(project);
    const store=transaction.objectStore('files');
    for(const [name,bytes] of files)store.add({id:project.id,name,bytes});
    projects.put({...current,convertedTo:project.id,convertedRevision:current.revision});
  };
  try{await completed;}catch(error){
    if(conflict)throw Error('The V2 project changed during conversion. Open it again.');
    throw error;
  }
}
