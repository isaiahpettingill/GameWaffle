const assert=require('node:assert/strict');
const {resolve}=require('node:path');
const {pathToFileURL}=require('node:url');
const {chromium}=require('playwright-core');

(async()=>{
  const browser=await chromium.launch({executablePath:process.env.CHROME_BIN||'/usr/bin/google-chrome',args:['--no-sandbox']});
  try{
    const page=await browser.newPage({viewport:{width:320,height:640},isMobile:true,hasTouch:true});
    await page.goto(pathToFileURL(resolve('web-built/standalone/player.html')).href);
    await page.getByLabel('Cartridge file').setInputFiles('examples/climb-ducky-climb/download/Climb-Ducky-Climb.waffle');
    const controls=page.getByRole('group',{name:'Touch controls'});
    const start=controls.getByRole('button',{name:'START',exact:true});
    const buttons=['A','B','X'].map(name=>controls.getByRole('button',{name,exact:true}));
    const check=async()=>{
      await start.waitFor();
      const faces=await Promise.all(buttons.map(button=>button.boundingBox()));
      assert.ok(faces.every(box=>box&&box.width>=42&&box.height>=42));
      const [a,b,x]=faces;
      assert.ok(a.x+a.width<=b.x&&b.x+b.width<=x.x,'A, B, and X should sit left to right');
      assert.ok(a.y<b.y&&b.y<x.y,'A, B, and X should slope down to the right');
      const bounds=await start.boundingBox();
      assert.ok(bounds.width>=60&&bounds.height>=40);
      assert.equal(await page.evaluate(()=>document.documentElement.scrollWidth>innerWidth),false);
    };
    await check();
    await page.setViewportSize({width:690,height:320});
    await check();
    console.log('Passed larger mobile touch controls, the A/B/X slope, and START in both orientations');
  }finally{await browser.close();}
})().catch(error=>{console.error(error);process.exitCode=1;});
