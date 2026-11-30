const {chromium}=require('playwright-core');
const assert=require('node:assert/strict');
const {spawn}=require('node:child_process');
const {cp,mkdtemp,readFile,rm,writeFile}=require('node:fs/promises');
const {tmpdir}=require('node:os');
const {join}=require('node:path');
const {once}=require('node:events');

(async()=>{
  const fixture=await mkdtemp(join(tmpdir(),'gw-room-style-'));
  let server,browser;
  try{
    await cp('demo',fixture,{recursive:true});
    const manifest=join(fixture,'project.json');
    const content=JSON.parse(await readFile(manifest,'utf8'));
    content.start='courtyard';
    await writeFile(manifest,JSON.stringify(content));
    server=spawn(process.execPath,['src/server.mjs','--project',fixture,'--port','0'],{stdio:['ignore','pipe','inherit']});
    const url=await new Promise((resolve,reject)=>{
      server.stdout.on('data',chunk=>{const port=String(chunk).match(/localhost:(\d+)/);if(port)resolve('http://127.0.0.1:'+port[1]);});
      server.once('exit',code=>reject(Error('Studio exited: '+code)));
    });
    browser=await chromium.launch({executablePath:process.env.CHROME_BIN||'/usr/bin/google-chrome',args:['--no-sandbox']});
    const page=await browser.newPage({viewport:{width:1280,height:820}});
    const inspector=page.locator('.inspector');
    const button=(within,name)=>within.getByRole('button',{name,exact:true});
    const project=()=>page.request.get(url+'/api/project').then(r=>r.json()).then(r=>r.project);
    const put=()=>page.waitForResponse(r=>r.url().endsWith('/api/project')&&r.request().method()==='PUT');
    await page.goto(url);
    await button(inspector,'Room').click();
    await button(inspector,'Duplicate room…').click();
    const copy=page.getByRole('dialog',{name:'Duplicate Room'});
    await copy.getByRole('textbox',{name:'Room name'}).fill('Crypt Template');
    const copied=page.waitForResponse(r=>r.url().endsWith('/api/room-copy/courtyard'));
    await button(copy,'Duplicate').click();
    const copiedResult=await copied;
    assert.ok(copiedResult.ok(),await copiedResult.text());
    await copy.waitFor({state:'hidden'});
    const rooms=(await project()).rooms;
    assert.deepEqual(rooms.crypt_template.layers,rooms.courtyard.layers);
    assert.deepEqual(rooms.crypt_template.entities,rooms.courtyard.entities);

    const nav=page.getByRole('navigation',{name:'Editor views'});
    await button(nav,'Game').click();
    const tables=page.getByRole('region',{name:'Encounter tables'});
    await button(tables,'New table…').click();
    const table=page.getByRole('dialog',{name:'New Encounter Table'});
    await table.getByRole('textbox',{name:'Table name'}).fill('Crypt den');
    let saved=put();await button(table,'Create table').click();assert.ok((await saved).ok());
    saved=put();await button(tables,'Add outcome').click();assert.ok((await saved).ok());
    assert.equal((await project()).encounters.crypt_den.choices[1].sprite,null);

    await button(nav,'Room').click();
    await page.locator('.project').getByRole('button',{name:'Top-down Courtyard',exact:true}).click();
    await button(inspector,'Room').click();
    const styles=page.getByRole('region',{name:'Room generation'});
    saved=put();await styles.getByLabel('Room style').selectOption('roguelike');assert.ok((await saved).ok());
    await button(styles,'Add room template').focus();
    await page.keyboard.press('ArrowDown');
    const pick=page.getByRole('dialog',{name:'Add room template'});
    await pick.getByRole('searchbox').fill('Crypt Template');
    await page.keyboard.press('Enter');
    saved=put();await button(styles,'Add').click();assert.ok((await saved).ok());
    saved=put();await styles.getByRole('checkbox',{name:'90°',exact:true}).check();assert.ok((await saved).ok());
    assert.deepEqual((await project()).rooms.courtyard.generation.templates[0].rotations,[0,90]);

    await page.setViewportSize({width:800,height:780});
    await page.reload();
    await nav.waitFor();
    const settings=button(page,'Settings');
    if(await settings.isVisible())await settings.click();
    await button(inspector,'Room').click();
    assert.equal(await styles.getByLabel('Room style').inputValue(),'roguelike');
    assert.ok(await styles.getByRole('checkbox',{name:'90°',exact:true}).isChecked());
    assert.equal(await page.evaluate(()=>document.documentElement.scrollWidth>innerWidth),false);
    await page.setViewportSize({width:1280,height:820});
    saved=put();await styles.getByLabel('Room style').selectOption('');assert.ok((await saved).ok());
    const {parseScript}=await import('../src/wafflescript.mjs');
    const path=url+'/api/room-script/courtyard';
    const existing=await page.request.get(path).then(r=>r.json());
    const script=parseScript(`on init
  init_properties
    property room_view = "top_down"
    dungeon_grid(3, 2, true)
    dungeon_template("crypt_template", 2, 3)
  end
end
on tick
  if room.has_door("right")
    set_dungeon_auto_doors(false)
  end
end`);
    const response=await page.request.put(path,{data:{...existing,events:script.events,source:null}});
    assert.ok(response.ok(),await response.text());
    await page.reload();
    await button(inspector,'Room').click();
    assert.equal(await styles.getByLabel('Room style').inputValue(),'roguelike');
    assert.ok(await styles.getByLabel('Room style').isDisabled());
    await button(styles,'Edit room generation script').click();
    await button(page,'Blocks').click();
    await button(page,'Fit blocks').click();
    await page.locator('.blocklyBlockCanvas .waffle_dungeon_grid').waitFor();
    await page.locator('.blocklyBlockCanvas .waffle_reporter_room_has_door').waitFor();
    await button(page,'Text').click();
    assert.match(await page.getByRole('textbox',{name:'WaffleScript source'}).innerText(),/dungeon_template\("crypt_template", 2, 3\)/);
    console.log('Passed room generation Settings, script ownership, Blockly and Text, duplication, persistence, and responsive controls');
  }finally{
    await browser?.close();
    if(server&&server.exitCode===null&&!server.signalCode){const exited=once(server,'exit');server.kill();await exited;}
    await rm(fixture,{recursive:true,force:true,maxRetries:3});
  }
})().catch(error=>{console.error(error);process.exitCode=1;});
