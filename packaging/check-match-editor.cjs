const {chromium}=require('playwright-core');
const assert=require('node:assert/strict');
const {spawn}=require('node:child_process');
const {cp,mkdtemp,rm}=require('node:fs/promises');
const {tmpdir}=require('node:os');
const {join}=require('node:path');
const {once}=require('node:events');

(async()=>{
  const fixture=await mkdtemp(join(tmpdir(),'gw-match-editor-'));
  let server,browser;
  try{
    await cp('examples/climb-ducky-climb',fixture,{recursive:true});
    server=spawn(process.execPath,['src/server.mjs','--project',fixture,'--port','0'],{stdio:['ignore','pipe','inherit']});
    const url=await new Promise((resolve,reject)=>{
      server.stdout.on('data',chunk=>{const port=String(chunk).match(/localhost:(\d+)/);if(port)resolve('http://127.0.0.1:'+port[1]);});
      server.once('exit',code=>reject(Error('Studio exited: '+code)));
    });
    browser=await chromium.launch({executablePath:process.env.CHROME_BIN||'/usr/bin/google-chrome',args:['--no-sandbox']});
    const page=await browser.newPage({viewport:{width:1160,height:800}});
    const path=url+'/api/room-script/everest';
    const response=await page.request.get(path);
    const unit=await response.json();
    const {parseScript}=await import('../src/wafflescript.mjs');
    const sample=parseScript(`on tick
  match 1 {
    1 | 2 => { change global.elapsed by 1 },
    _ => { return },
  }
end`);
    const stored=await page.request.put(path,{data:{...unit,source:null,events:{...unit.events,tick:sample.events.tick}}});
    assert.ok(stored.ok(),await stored.text());
    const button=name=>page.getByRole('button',{name,exact:true});
    await page.goto(url);
    await page.getByRole('navigation',{name:'Editor views'}).getByRole('button',{name:'Code',exact:true}).click();
    await page.getByLabel('Script file',{exact:true}).selectOption('room:everest');
    await button('Blocks').click();
    await button('Fit blocks').click();
    const match=page.locator('.blocklyBlockCanvas .waffle_match');
    const remove=match.locator('image[alt="Remove match arm"]');
    assert.equal(await remove.count(),2);
    await match.locator('image[alt="Add match arm"]').click();
    assert.equal(await remove.count(),3);
    await match.getByText('1 | 2',{exact:true}).click();
    const pattern=page.locator('input.blocklyHtmlInput');
    await pattern.fill('4 | 5');
    await pattern.press('Enter');
    const positions=await Promise.all((await remove.all()).map(async icon=>({icon,y:(await icon.boundingBox()).y})));
    await positions.sort((left,right)=>left.y-right.y)[1].icon.click();
    await button('Text').click();
    const text=await page.getByRole('textbox',{name:'WaffleScript source'}).innerText();
    const parsed=parseScript(text);
    assert.deepEqual(parsed.events.tick[0].arms,[{patterns:[4,5],body:sample.events.tick[0].arms[0].body},sample.events.tick[0].arms[1]]);
    console.log('Passed Match Text/Blockly round trip, editing patterns, adding and removing arms');
  }finally{
    await browser?.close();
    if(server&&server.exitCode===null&&!server.signalCode){const exited=once(server,'exit');server.kill();await exited;}
    await rm(fixture,{recursive:true,force:true,maxRetries:3});
  }
})().catch(error=>{console.error(error);process.exitCode=1;});
