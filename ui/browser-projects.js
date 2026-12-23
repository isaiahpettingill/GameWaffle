export const browserStudio=import.meta.env.VITE_GAMEWAFFLE_WEB_STUDIO==='1';

export async function connectBrowserStudio(){
  if(!('serviceWorker' in navigator)||!('indexedDB' in window)){
    throw Error('Open Studio over HTTPS or localhost in a browser with local storage enabled.');
  }
  const worker=new URL('./studio-sw.js',document.baseURI);
  const controlled=()=>navigator.serviceWorker.controller?.scriptURL===worker.href;
  await navigator.serviceWorker.register(worker,{type:'module',updateViaCache:'none'});
  if(controlled())return;
  await new Promise((resolve,reject)=>{
    const onChange=()=>{if(controlled())finish();};
    const timer=setTimeout(()=>finish(Error('Studio could not start. Reload the page to try again.')),15000);
    function finish(error){
      clearTimeout(timer);
      navigator.serviceWorker.removeEventListener('controllerchange',onChange);
      if(error)reject(error);else resolve();
    }
    navigator.serviceWorker.addEventListener('controllerchange',onChange);
    onChange();
  });
}

export async function browserProjectApi(action,values={}){
  const url=new URL('./browser-projects',navigator.serviceWorker.controller?.scriptURL??document.baseURI);
  let init;
  if(action==='new'){
    init={method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify(values)};
  }else if(action==='open'){
    url.searchParams.set('open',values.path);
    init={method:'POST'};
  }else if(action==='import'){
    url.searchParams.set('import','1');
    init={method:'POST',body:values.file};
  }else if(action==='delete'){
    url.searchParams.set('id',values.id);
    init={method:'DELETE'};
  }
  const response=await fetch(url,init);
  const result=await response.json();
  if(!response.ok)throw Error(result.error??'Could not open browser storage.');
  return result;
}
