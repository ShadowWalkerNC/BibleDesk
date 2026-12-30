// Usage: node tests/rust-mobile.mjs <local private preview executable> [--ui | --android | --study]
import assert from 'node:assert/strict';
import {spawn} from 'node:child_process';
import {once} from 'node:events';
import {createRequire} from 'node:module';
import {createInterface} from 'node:readline';
import {readFileSync} from 'node:fs';
import {resolve} from 'node:path';
import {guestReader} from '../mobile/reader.mjs';
import {books,payload,meta} from './fiction.mjs';

const safe=Object.fromEntries(['SystemRoot','WINDIR','TEMP','TMP','PATH','HOME','LANG'].filter(k=>process.env[k]).map(k=>[k,process.env[k]]));
const child=spawn(resolve(process.argv[2]),['--mobile-preview'],{env:safe,stdio:['ignore','pipe','pipe'],windowsHide:true});
const closed=once(child,'close');
const deadline=setTimeout(()=>child.kill(),45000);
let browser;
try {
  const lines=createInterface({input:child.stdout});
  const first=await Promise.race([once(lines,'line'),closed.then(()=>{throw Error('Preview exited early')})]);
  const base=first[0];
  assert.match(base,/^http:\/\/127\.0\.0\.1:\d+\/mobile\/$/);
  const origin=new URL(base).origin;
  const send=(path,opts={})=>fetch(new URL(path,base),{redirect:'error',credentials:'omit',signal:AbortSignal.timeout(4000),...opts});
  if(process.argv.includes('--study')){
    const {contract,worksheet}=await import('./study.mjs');
    await contract(send);
    const {chromium}=createRequire(import.meta.url)('playwright');
    browser=await chromium.launch({headless:true,chromiumSandbox:true,env:safe,
      ...(process.env.BD_HEADLESS_SHELL?{executablePath:process.env.BD_HEADLESS_SHELL}:{})});
    await worksheet(browser,base);
  } else if(process.argv.includes('--android')){
    // Playwright descriptor only. This is neither an emulator nor a WebView APK.
    const {devices,chromium}=createRequire(import.meta.url)('playwright');
    const device=devices['Pixel 9'];
    assert.ok(device?.isMobile && device.hasTouch);
    browser=await chromium.launch({headless:true,chromiumSandbox:true,env:safe,
      ...(process.env.BD_HEADLESS_SHELL?{executablePath:process.env.BD_HEADLESS_SHELL}:{})});
    const ctx=await browser.newContext({...device,serviceWorkers:'block',acceptDownloads:false});
    const errors=[];
    await ctx.route('**/*',r=>{
      const req=r.request();
      if(new URL(req.url()).origin!==origin || req.method()!=='GET'||req.headers().authorization||req.headers().cookie){
        errors.push('Unexpected endpoint'); return r.abort();
      }
      return r.continue();
    });
    const p=await ctx.newPage();
    p.on('pageerror',e=>errors.push(e.message));
    p.setDefaultTimeout(4000);
    await p.goto(base);
    await p.locator('#v6').waitFor();
    assert.ok(await p.evaluate(()=>isSecureContext && navigator.maxTouchPoints>0 && /Android/.test(navigator.userAgent)));
    const manifest=await p.evaluate(async()=> (await fetch(document.querySelector('link[rel=manifest]').href,{credentials:'omit'})).json());
    for(const k of ['start_url','scope','id'])assert.equal(manifest[k],'/mobile/');
    assert.equal(manifest.display,'standalone');
    await p.getByRole('combobox',{name:'Verse',exact:true}).selectOption('5');
    await p.getByRole('button',{name:'Save',exact:true}).tap();
    await p.setViewportSize(devices['Pixel 9 landscape'].viewport);
    await p.evaluate(()=>{document.documentElement.style.fontSize='125%'});
    assert.equal(await p.locator('#v5').getAttribute('aria-current'),'true');
    assert.equal(await p.locator('#mark').getAttribute('aria-pressed'),'true');
    await p.getByRole('button',{name:'Note',exact:true}).tap();
    await p.locator('#text').fill('Fictional rotation check');
    await p.keyboard.press('Escape');
    assert.equal(await p.evaluate(()=>document.activeElement.id),'note');
    await p.setViewportSize(device.viewport);
    await p.getByRole('button',{name:'Edit note'}).tap();
    assert.equal(await p.locator('#text').inputValue(),'Fictional rotation check');
    assert.ok(await p.evaluate(()=>document.documentElement.scrollWidth<=innerWidth && localStorage.length===0));
    assert.deepEqual(errors,[]);
    console.log('PASS Pixel 9 browser emulation, manifest scope, rotation, enlarged text, note focus and guest isolation');
  } else {
    for(const file of ['index.html','reader.css','reader.mjs','pins.mjs','page.mjs','study.mjs','app.webmanifest','book.svg']){
      const res=await send(file==='index.html'?'./':file);
      assert.equal(res.status,200);
      assert.equal(res.headers.get('cache-control'),'no-store');
      assert.match(res.headers.get('content-security-policy'),/connect-src 'self'/);
      assert.deepEqual(Buffer.from(await res.arrayBuffer()),readFileSync(new URL('../mobile/'+file,import.meta.url)));
    }
    const health=await (await send('/api/v1/health')).json();
    assert.equal(health.mode,'loopback-mobile-fixture');
    assert.equal(health.sync_routes,false);
    assert.equal(health.hosted_issuer,false);
    assert.equal(health.catalog_sha256,meta.catalog_sha256);
    assert.equal((await send('/api/v1/sync/consent',{method:'POST'})).status,404);
    assert.equal((await send('/api/v1/chapters/WEB/Harbor/1')).status,404);
    assert.equal((await send('/mobile/fixture.json')).status,404);
    const client=guestReader(send,()=>{throw Error('Unexpected guest storage')});
    let chapters=0,slots=0,blanks=0;
    for(const [edition,all] of Object.entries(books)) for(const [book,sections] of Object.entries(all)) {
      for(let c=1;c<=sections.length;c++){
        const {chapter}=await client.open({edition,book,chapter:c,verse:1});
        assert.deepEqual(chapter,payload('/api/v1/chapters/'+edition+'/'+book+'/'+c));
        chapters++;slots+=chapter.verses.length;
        blanks+=chapter.verses.filter(v=>v.text===null).length;
      }
    }
    console.log('Rust v1 parity', {chapters,slots,blanks,assets:7,hash:health.artifact_sha256});
    if(process.argv.includes('--ui')){
      const {chromium}=createRequire(import.meta.url)('playwright');
      browser=await chromium.launch({headless:true,chromiumSandbox:true,env:safe,
        ...(process.env.BD_HEADLESS_SHELL?{executablePath:process.env.BD_HEADLESS_SHELL}:{})});
      const ctx=await browser.newContext({viewport:{width:390,height:844},hasTouch:true,isMobile:true,serviceWorkers:'block',acceptDownloads:false});
      const failures=[];
      let reads=0;
      await ctx.route('**/*',async r=>{
        const req=r.request(),url=new URL(req.url());
        if(url.origin!==origin || req.method()!=='GET'||req.headers().authorization||req.headers().cookie){
          failures.push('Forbidden request'); return r.abort();
        }
        if(url.pathname.startsWith('/api/v1/chapters/')) reads++;
        return r.continue();
      });
      const p=await ctx.newPage();
      p.setDefaultTimeout(5000);
      p.on('pageerror',e=>failures.push(e.message));
      await p.goto(base);
      const el=id=>p.locator('#'+id), wait=id=>el(id).waitFor({state:'visible'});
      await wait('v3');
      await el('v3').tap();await el('mark').tap();await el('note').tap();
      await el('text').fill('Guest fixture draft');await el('done').tap();
      await el('edition').selectOption('QB');await wait('v3');
      assert.equal(await el('v3').getAttribute('aria-current'),'true');
      assert.ok(await el('note').isDisabled());
      await el('edition').selectOption('QA');await wait('v3');
      assert.equal(await el('mark').getAttribute('aria-pressed'),'true');
      await el('note').tap();assert.equal(await el('text').inputValue(),'Guest fixture draft');await el('done').tap();
      await el('previous').tap();await wait('v1');
      assert.equal(await el('title').innerText(),'Garden 1');
      await el('book').selectOption('Harbor');await wait('v5');
      await el('verse').selectOption('3');
      await p.getByText('Offline reading',{exact:true}).tap();
      await el('keep').tap();
      assert.deepEqual(await p.evaluate(()=>JSON.parse(localStorage.getItem(localStorage.key(0)))),payload('/api/v1/chapters/QA/Harbor/1'));
      await ctx.setOffline(true);
      await el('next').tap();await wait('recovery');
      await el('previous').tap();await wait('recovery');
      await el('saved').tap();await wait('v3');
      assert.match(await el('status').innerText(),/Saved copy/);
      await ctx.setOffline(false);
      await p.reload();await wait('v3');
      assert.equal(await el('summary').innerText(),'Saved verses (0)');
      assert.ok(reads>=5);
      assert.deepEqual(failures,[]);
      console.log('PASS actual Rust to headless mobile browser, opt-in offline recovery and tab isolation');
    }
  }
} finally {
  clearTimeout(deadline);
  child.kill();
  await closed;
  if(browser) await browser.close();
  console.log('Private child closed');
}
