import './style.css';
import {browserStudio,connectBrowserStudio,browserProjectApi} from './browser-projects.js';

const target=document.getElementById('app');
const params=new URLSearchParams(location.search);
function painted(){return new Promise(resolve=>requestAnimationFrame(()=>setTimeout(resolve,0)));}
function status(text){const node=target.querySelector('[role="status"]');if(node)node.textContent=text;}
async function start(){
  const launch=params.has('launch')?JSON.parse(sessionStorage.getItem('gw-launch')??'null'):null;
  const direct=params.get('open');
  if(params.has('launch')&&!launch)throw Error('Choose the project again in Project Manager.');
  if(launch||direct||params.has('startup')){
    const {action,values}=launch??(direct?{action:'open',values:{path:direct}}:{action:'startup',values:{}});
    sessionStorage.removeItem('gw-launch');
    status(action==='new'?'Creating project…':'Opening project…');
    await painted();
    let result;
    if(browserStudio){
      await connectBrowserStudio();
      result=await browserProjectApi(action,values);
    }else{
      const response=await fetch('./',{method:'POST',body:new URLSearchParams({action,...values})});
      if(!response.ok)throw Error(await response.text());
      result=await response.json();
    }
    location.replace(result.url);
    return;
  }
  // A bookmarked browser project also gets the shell before migration.
  if(browserStudio){
    const match=/\/p\/([0-9a-f-]{36})\/(?:index\.html)?$/.exec(location.pathname);
    if(match){
      await painted();
      const result=await browserProjectApi('open',{path:match[1]});
      if(new URL(result.url).pathname!==location.pathname.replace(/index\.html$/,'')){
        location.replace(result.url);return;
      }
    }
  }
  const [{mount},{default:Editor}]=await Promise.all([import('svelte'),import('./Editor.svelte')]);
  target.replaceChildren();
  mount(Editor,{target});
}

start().catch(error=>{
  status(error.message);
  const back=document.createElement('a');
  back.href=browserStudio?new URL('projects.html',navigator.serviceWorker.controller?.scriptURL??location.href):'./projects';
  back.textContent='Project Manager';
  target.append(back);
});
