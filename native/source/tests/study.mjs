import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {readFileSync,writeFileSync} from 'node:fs';
import {join} from 'node:path';
import {packs} from '../mobile/pins.mjs';

const fixture=file=>readFileSync(new URL('../mobile/'+file,import.meta.url));
const index=createHash('sha256').update(fixture('links.json')).digest('hex');
const books=JSON.parse(fixture('fixture.json'));
const root='/api/v1/study/';

export async function contract(send) {
  // Independent expectations for every editorial edge and both editions.
  const cases=[
    ['Garden',1,2,[['Garden',1,3]]],['Harbor',1,1,[['Harbor',2,4]]],
    ['Harbor',1,3,[['Harbor',1,5]]],['Harbor',1,5,[['Harbor',1,3]]],
    ['Harbor',1,6,[['Harbor',2,1]]],['Harbor',2,4,[]]
  ];
  for(const edition of ['QA','QB']) for(const [book,chapter,verse,to] of cases) {
    const r=await send(root+[edition,book,chapter,verse].join('/'));
    assert.equal(r.headers.get('cache-control'),'no-store');
    const text=books[edition][book][chapter-1][verse-1];
    if(!text) {
      assert.equal(r.status,404);
      assert.deepEqual(await r.json(),{api:'v1',error:'study_unavailable'});
      continue;
    }
    const links=to.filter(([b,c,v])=>books[edition][b][c-1][v-1]);
    assert.equal(r.status,200);
    assert.deepEqual(await r.json(),{api:'v1',edition,book,chapter,verse,text,links,
      pack_sha256:packs[edition],rights:'synthetic test only',index_sha256:index,unavailable:to.length-links.length});
  }
  for(const [path,status,headers] of [
    ['unknown/Harbor/1/3',404],['QA/harbor/1/3',404],['QA/Harbor/1/03',400],
    ['QA/Harbor/1x/3',400],['QA/Harbor/1/3?owner=test',400],['QA/Harbor/1/3',403,{Authorization:'invalid'}]
  ]) assert.equal((await send(root+path,{headers})).status,status);
  console.log('PASS Rust study HTTP 12 source cases and 6 refusals');
}

export async function worksheet(browser,base) {
  const ctx=await browser.newContext({viewport:{width:320,height:568},hasTouch:true,serviceWorkers:'block'});
  const errors=[];
  let mutate=null;
  await ctx.route('**/*',r=>{
    const req=r.request(), url=new URL(req.url());
    if(url.origin!==new URL(base).origin || req.method()!=='GET' || req.headers().authorization || req.headers().cookie){
      errors.push('unexpected request'); return r.abort();
    }
    if(url.pathname.startsWith(root)&&mutate) return mutate(r);
    return r.continue();
  });
  const p=await ctx.newPage();
  p.on('pageerror',e=>errors.push(e.message));
  p.setDefaultTimeout(4500);
  const el=id=>p.locator('#'+id);
  const close=async()=>{await p.keyboard.press('Escape');await el('sheet').waitFor({state:'hidden'});};
  const open=async()=>{await el('study').tap();await el('worksheet').waitFor();};
  await p.goto(base);
  await el('v3').tap();
  await el('note').tap();
  await el('text').fill('PRIVATE_GUEST_SENTINEL');
  await el('done').tap();
  await open();
  assert.equal(await p.evaluate(()=>document.activeElement.id),'closeSheet');
  assert.equal(await el('citation').textContent(),'Harbor 1:3 · QA');
  assert.equal(await el('quote').textContent(),books.QA.Harbor[0][2]);
  assert.equal(await el('links').textContent(),'Harbor 1:5 · QA');
  for(const [width,height] of [[320,568],[844,390]]){
    await p.setViewportSize({width,height});
    assert.ok(await p.evaluate(()=>{
      const d=document.getElementById('sheet');
      return d.scrollWidth<=d.clientWidth && document.documentElement.scrollWidth<=innerWidth &&
        [...d.querySelectorAll('button')].every(b=>b.offsetHeight>=44 && b.offsetWidth>=44);
    }));
  }
  await el('printSheet').scrollIntoViewIfNeeded();
  const printed=p.waitForEvent('console',{predicate:e=>e.text()==='beforeprint'});
  await p.evaluate(()=>addEventListener('beforeprint',()=>console.log('beforeprint'),{once:true}));
  await el('printSheet').click();
  await printed;
  await p.pdf({path:join(process.env.TEMP,'study.pdf'),format:'A4',margin:{top:'14mm',bottom:'14mm',left:'14mm',right:'14mm'}});
  await el('links').getByRole('button').click();
  await p.locator('#v5[aria-current=true]').waitFor();
  await el('edition').selectOption('QB');
  await p.locator('#v5[aria-current=true]').waitFor();
  await open();
  assert.equal(await el('citation').textContent(),'Harbor 1:5 · QB');
  assert.match(await el('linkStatus').textContent(),/unavailable/);
  assert.equal(await el('links').textContent(),'');
  await close();
  assert.equal(await p.evaluate(()=>document.activeElement.id),'study');
  await el('v3').click();
  assert.ok(await el('study').isDisabled());
  console.log('PASS exact text, print action + PDF generated, phone/landscape fit, focus, crosslink, edition blank');
  await el('v6').click();
  let release,started,finished;
  const hold=new Promise(r=>release=r), waiting=new Promise(r=>started=r), done=new Promise(r=>finished=r);
  mutate=async route=>{
    const response=await route.fetch();
    started(); await hold;
    try {await route.fulfill({response});} finally {finished();}
  };
  await el('study').click();
  await waiting;
  assert.ok(await el('printSheet').isDisabled());
  await close();
  mutate=null;
  await el('v1').click();
  await open();
  release();await done;
  assert.equal(await el('citation').textContent(),'Harbor 1:1 · QB');
  assert.equal(await el('links').textContent(),'Harbor 2:4 · QB');
  await el('links').getByRole('button').click();
  await p.locator('#v4[aria-current=true]').waitFor();
  assert.equal(await el('chapter').inputValue(),'2');
  await open();
  assert.match(await el('linkStatus').textContent(),/No links/);
  assert.equal(await el('links').textContent(),'');
  await p.pdf({path:join(process.env.TEMP,'after.pdf'),format:'A4'});
  await close();
  console.log('PASS delayed previous response discarded, cross-chapter target, empty state');
  for(const fault of [{rights:'unknown'},{pack_sha256:packs.QA},{index_sha256:'unverified'},{verse:1},{text:'other'},null]){
    mutate=async route=>{
      if(!fault) return route.abort();
      const response=await route.fetch();
      await route.fulfill({response,json:{...await response.json(),...fault}});
    };
    await el('study').click();
    await p.getByText(/Could not verify sources/).waitFor();
    assert.ok(await el('worksheet').isHidden() && await el('printSheet').isDisabled());
    assert.equal(await el('quote').textContent(),'');
    await close();
  }
  assert.deepEqual(errors,[]);
  await ctx.close();
  console.log('PASS client rejects wrong rights, edition hash, index hash, target, text, offline error');
}
