import './style.css';

const target=document.getElementById('app');
const opening=location.pathname==='/index.html'&&new URLSearchParams(location.search).get('open');

async function start(){
  if(opening){
    await new Promise(resolve=>requestAnimationFrame(()=>setTimeout(resolve,0)));
    const response=await fetch('./',{method:'POST',body:new URLSearchParams({action:'open',path:opening})});
    if(!response.ok)throw Error(await response.text());
    const {url}=await response.json();
    location.replace(url);
    return;
  }
  const [{mount},{default:Editor}]=await Promise.all([import('svelte'),import('./Editor.svelte')]);
  target.replaceChildren();
  mount(Editor,{target});
}

start().catch(error=>{
  const status=target.querySelector('[role="status"]');
  if(status)status.textContent=error.message;
  const back=document.createElement('a');
  back.href='./projects';
  back.textContent='Project Manager';
  target.append(back);
});
