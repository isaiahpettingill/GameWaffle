const {chromium}=require('playwright-core');
const assert=require('node:assert/strict');
const {spawn}=require('node:child_process');
const {cp,mkdtemp,readFile,rm}=require('node:fs/promises');
const {tmpdir}=require('node:os');
const {join}=require('node:path');
const {once}=require('node:events');

(async()=>{
  const fixture=await mkdtemp(join(tmpdir(),'gw-text-editor-'));
  const project=join(fixture,'climb-ducky-climb');
  let server,browser;
  try{
    await cp('examples/climb-ducky-climb',project,{recursive:true});
    server=spawn(process.execPath,['src/server.mjs','--project',project,'--port','0'],{stdio:['ignore','pipe','inherit']});
    const url=await new Promise((resolve,reject)=>{
      server.stdout.on('data',chunk=>{const port=String(chunk).match(/localhost:(\d+)/);if(port)resolve('http://127.0.0.1:'+port[1]);});
      server.once('exit',code=>reject(Error('Studio exited: '+code)));
    });
    browser=await chromium.launch({executablePath:process.env.CHROME_BIN||'/usr/bin/google-chrome',args:['--no-sandbox']});
    const page=await browser.newPage({viewport:{width:1280,height:800}});
    const text=page.getByRole('textbox',{name:'WaffleScript source'});
    const view=name=>page.getByRole('button',{name,exact:true});
    const picker=page.getByLabel('Script file',{exact:true});
    const code=async()=>{await page.goto(url);await page.getByRole('navigation',{name:'Editor views'}).getByRole('button',{name:'Code',exact:true}).click();};
    await code();
    await picker.selectOption('room:everest');
    await page.locator('.blocklySvg:visible').waitFor();
    assert.equal(await view('Blocks').getAttribute('aria-pressed'),'true');
    await view('Text').click();
    await text.waitFor();
    assert.match(await text.innerText(),/set_room_border\("open"\)/);
    await view('Blocks').click();
    await view('Fit blocks').click();
    const border=page.locator('.blocklyBlockCanvas .waffle_set_room_border');
    await border.getByText('open',{exact:true}).click();
    const savedRoom=page.waitForResponse(res=>res.url().endsWith('/api/room-script/everest')&&res.request().method()==='PUT');
    await page.locator('.blocklyMenuItem').filter({hasText:/^closed$/i}).click();
    const roomResult=await savedRoom;
    assert.ok(roomResult.ok(),await roomResult.text());
    assert.match(await readFile(join(project,'scripts/rooms/everest.json5'),'utf8'),/border: 'closed'/);

    await page.setViewportSize({width:800,height:760});
    await code();
    await picker.selectOption('room:everest');
    await view('Text').click();
    await text.locator('.cm-line').filter({hasText:/set_room_border\("closed"\)/}).waitFor();
    await picker.selectOption('module:ledges');
    await text.locator('.cm-line').filter({hasText:/proc load_timed/}).waitFor();
    const savedModule=page.waitForResponse(res=>res.url().endsWith('/api/module/ledges')&&res.request().method()==='PUT');
    await text.focus();
    await page.keyboard.press(process.platform==='darwin'?'Meta+Home':'Control+Home');
    await page.keyboard.insertText('# Edited in Studio\n');
    const moduleResult=await savedModule;
    assert.ok(moduleResult.ok(),await moduleResult.text());
    assert.match(await readFile(join(project,'scripts/modules/ledges.ws'),'utf8'),/^# Edited in Studio/);
    await view('Blocks').click();
    await view('Fit blocks').click();
    await page.locator('.blocklyBlockCanvas .waffle_array_append').first().waitFor();
    await view('Text').click();
    assert.match(await text.innerText(),/^# Edited in Studio/);
    assert.equal(await page.evaluate(()=>document.documentElement.scrollWidth>innerWidth),false);
    console.log('Passed default Blocks view, JSON5 edit in Blockly and reopen, and WaffleScript module edit in both views');
  }finally{
    await browser?.close();
    if(server&&server.exitCode===null&&!server.signalCode){const exited=once(server,'exit');server.kill();await exited;}
    await rm(fixture,{recursive:true,force:true,maxRetries:3});
  }
})().catch(error=>{console.error(error);process.exitCode=1;});
