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
    const sample=parseScript(`enum Mode { Idle, Moving(integer) }
bitflags State { Alive, Facing }
on tick
  match 1 {
    1 | 2 => { change global.elapsed by 1 },
    _ => { return },
  }
  let current = Mode::Moving((State::Alive | State::Facing) // 3)
  match current {
    Mode::Idle => { return },
    Mode::Moving(speed) => { global.speed = speed },
  }
end`);
    const stored=await page.request.put(path,{data:{...unit,types:sample.types,source:null,events:{...unit.events,tick:sample.events.tick}}});
    assert.ok(stored.ok(),await stored.text());
    const button=name=>page.getByRole('button',{name,exact:true});
    await page.goto(url);
    await page.getByRole('navigation',{name:'Editor views'}).getByRole('button',{name:'Code',exact:true}).click();
    await page.getByLabel('Script file',{exact:true}).selectOption('room:everest');
    await button('Blocks').click();
    await button('Fit blocks').click();
    const match=page.locator('.blocklyBlockCanvas .waffle_match').filter({hasText:'1 | 2'});
    assert.equal(await page.locator('.blocklyBlockCanvas .waffle_type_decl').count(),2);
    await page.locator('.blocklyBlockCanvas .waffle_let').waitFor();
    const localIcon=alt=>`:scope image[alt="${alt}"]:not(:scope .waffle_match image)`;
    const remove=match.locator(localIcon('Remove match arm'));
    assert.equal(await remove.count(),2);
    await match.locator(localIcon('Add match arm')).click();
    assert.equal(await remove.count(),3);
    await match.getByText('1 | 2',{exact:true}).click();
    const pattern=page.locator('input.blocklyHtmlInput');
    await pattern.fill('4 | 5');
    await pattern.press('Enter');
    const editedMatch=page.locator('.blocklyBlockCanvas .waffle_match').filter({hasText:'4 | 5'});
    const positions=await Promise.all((await editedMatch.locator(localIcon('Remove match arm')).all()).map(async icon=>({icon,y:(await icon.boundingBox()).y})));
    const saved=page.waitForResponse(async result=>{
      if(result.url()!==path||result.request().method()!=='PUT')return false;
      const sent=result.request().postDataJSON();
      const arms=(sent.source?parseScript(sent.source):sent).events.tick[0].arms;
      return arms.length===2&&arms[0].patterns[0]===4;
    });
    await positions.sort((left,right)=>left.y-right.y)[1].icon.click();
    await button('Text').click();
    assert.ok((await saved).ok());
    await page.getByRole('textbox',{name:'WaffleScript source'}).getByText('4 | 5 => {',{exact:true}).waitFor();
    const parsed=await page.request.get(path).then(result=>result.json());
    assert.deepEqual(parsed.events.tick[0].arms,[{patterns:[4,5],body:sample.events.tick[0].arms[0].body},sample.events.tick[0].arms[1]]);
    assert.deepEqual(parsed.types,JSON.parse(JSON.stringify(sample.types)));
    assert.deepEqual(parsed.events.tick.slice(1),sample.events.tick.slice(1));
    console.log('Passed Match arm editing and round trips for stack enums, let, and bitflags');
  }finally{
    await browser?.close();
    if(server&&server.exitCode===null&&!server.signalCode){const exited=once(server,'exit');server.kill();await exited;}
    await rm(fixture,{recursive:true,force:true,maxRetries:3});
  }
})().catch(error=>{console.error(error);process.exitCode=1;});
