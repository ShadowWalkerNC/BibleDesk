// Installed Playwright and its headless shell only. No browser downloads or running service.
import assert from 'node:assert/strict';
import {createRequire} from 'node:module';
import {readFileSync} from 'node:fs';
import {payload} from './fiction.mjs';

const {chromium}=createRequire(import.meta.url)('playwright');
const base='http://127.0.0.1:47471';
const types={'index.html':'text/html','page.mjs':'text/javascript','study.mjs':'text/javascript','reader.mjs':'text/javascript','pins.mjs':'text/javascript',
  'reader.css':'text/css','app.webmanifest':'application/manifest+json','book.svg':'image/svg+xml'};
const browser=await chromium.launch({headless:true,chromiumSandbox:true,
  ...(process.env.BD_HEADLESS_SHELL?{executablePath:process.env.BD_HEADLESS_SHELL}:{}),
  env:Object.fromEntries(['SystemRoot','WINDIR','TEMP','TMP','PATH','HOME','LANG'].filter(k=>process.env[k]).map(k=>[k,process.env[k]]))});
const faults=[];
let offline=false, stale=false;
try {
  const context=await browser.newContext({hasTouch:true,isMobile:true,serviceWorkers:'block',acceptDownloads:false});
  await context.route('**/*',async route=>{
    const req=route.request(),u=new URL(req.url());
    if(u.origin!==base||u.search||req.method()!=='GET'||req.headers().authorization||req.headers().cookie){
      faults.push('Forbidden request');return route.abort();
    }
    const file=u.pathname.slice('/mobile/'.length)||'index.html';
    if(u.pathname.startsWith('/mobile/')&&Object.hasOwn(types,file)){
      return route.fulfill({contentType:types[file],body:readFileSync(new URL('../mobile/'+file,import.meta.url))});
    }
    if(u.pathname.startsWith('/api/v1/')){
      if(offline) return route.abort();
      const data=payload(u.pathname);
      if(stale && data.verses) data.pack_sha256='stale';
      return route.fulfill({json:data});
    }
    faults.push(u.pathname);return route.abort();
  });
  const p=await context.newPage();
  p.setDefaultTimeout(4000);
  p.on('pageerror',e=>faults.push(e.message));
  const find=id=>p.locator('#'+id);
  const wait=async id=>find(id).waitFor({state:'visible'});
  await p.goto(base+'/mobile/');
  await wait('v3');
  for(const [width,height] of [[320,568],[375,667],[390,844],[430,932],[844,390],[768,1024]]){
    await p.setViewportSize({width,height});
    const m=await p.evaluate(()=>{
      const rects=[...document.querySelectorAll('button,input,select,summary,textarea')].map(x=>x.getBoundingClientRect()).filter(r=>r.width&&r.height);
      return {width:document.documentElement.scrollWidth,minHeight:Math.min(...rects.map(r=>r.height)),minWidth:Math.min(...rects.map(r=>r.width)),
        outside:rects.filter(r=>r.left < -0.5 || r.right > innerWidth+0.5).length};
    });
    console.log(width,height,m);
    assert.ok(m.width<=width && !m.outside && m.minHeight>=44 && m.minWidth>=44);
  }
  await p.setViewportSize({width:390,height:844});
  await find('v3').tap();await find('mark').tap();await find('note').tap();
  await find('text').fill('Fictional note');await p.keyboard.press('Escape');
  assert.equal(await p.evaluate(()=>document.activeElement.id),'note');
  await find('edition').selectOption('QB');await wait('v3');
  assert.equal(await find('v3').getAttribute('aria-current'),'true');
  assert.match(await find('v3').innerText(),/No text/);
  assert.ok(await find('mark').isDisabled());
  await find('edition').selectOption('QA');await wait('v3');
  assert.equal(await find('mark').getAttribute('aria-pressed'),'true');
  await find('note').tap();assert.equal(await find('text').inputValue(),'Fictional note');
  await find('done').tap();
  await find('find').fill('zzzz');assert.match(await find('status').innerText(),/No matching/);
  assert.ok(await find('actions').isHidden());
  await find('find').fill('lantern');assert.equal(await p.locator('.verseRow').count(),1);
  await find('next').tap();await wait('v1');assert.equal(await find('title').innerText(),'Harbor 2');
  await find('summary').tap();await p.locator('#marks button').first().tap();await wait('v3');
  assert.equal(await find('verse').inputValue(),'3');
  assert.equal(await p.evaluate(()=>localStorage.length),0);
  await p.getByText('Offline reading',{exact:true}).tap();
  await find('keep').tap();
  assert.deepEqual(await p.evaluate(()=>JSON.parse(localStorage.getItem(localStorage.key(0)))),payload('/api/v1/chapters/QA/Harbor/1'));
  stale=true;
  await find('next').tap();await wait('recovery');
  assert.equal(await p.locator('.verseRow').count(),0);
  stale=false;offline=true;
  await find('previous').tap();await wait('recovery');
  await find('saved').tap();await wait('v1');
  assert.match(await find('status').innerText(),/Saved copy/);
  await find('forget').tap();assert.equal(await p.evaluate(()=>localStorage.length),0);
  offline=false;await p.reload();await wait('v3');
  assert.equal(await find('summary').innerText(),'Saved verses (0)');
  await find('v3').tap();await find('note').tap();assert.equal(await find('text').inputValue(),'');
  assert.deepEqual(faults,[]);
  console.log('PASS synthetic routed UI, no Rust process or physical device');
} finally { await browser.close(); }
