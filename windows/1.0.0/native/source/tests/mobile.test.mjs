import test from 'node:test';
import assert from 'node:assert/strict';
import {books, payload} from './fiction.mjs';
import {guestReader, home, adjacent, reference} from '../mobile/reader.mjs';

function fixture() {
  const values=new Map(), requests=[];
  const storage={getItem:k=>values.get(k)??null,setItem:(k,v)=>values.set(k,v),removeItem:k=>values.delete(k)};
  let load=payload;
  const reader=guestReader(async (url,opts)=>{
    requests.push(url);
    assert.equal(opts.credentials,'omit');
    assert.equal(opts.cache,'no-store');
    assert.equal(opts.redirect,'error');
    assert.deepEqual(opts.headers,{Accept:'application/json'});
    return Response.json(await load(url));
  },()=>storage);
  return {reader,values,requests,change:fn=>{load=fn;}};
}

test('all six exact fixture chapters, ordered slots, navigation and bounds',async()=>{
  const {reader,values}=fixture();
  for(const [edition,all] of Object.entries(books)) for(const [book,chapters] of Object.entries(all)){
    for(const [i,chapter] of chapters.entries()){
      const view=await reader.open({edition,book,chapter:i+1,verse:1});
      assert.deepEqual(view.chapter.verses.map(r=>r.text),chapter);
    }
  }
  assert.equal(adjacent(home,-1).book,'Garden');
  assert.equal(adjacent(home,1).chapter,2);
  assert.equal(adjacent(adjacent(home,1),1),null);
  for(const patch of [{edition:'WEB'},{book:'other'},{chapter:99},{chapter:'1x'},{verse:999},{verse:0}]){
    assert.throws(()=>reference({...home,...patch}));
  }
  assert.equal(values.size,0);
});

test('edition anchor, no-hit search, blank slot and independent ephemeral guest state', async()=>{
  const {reader:r,values}=fixture();
  await r.open(home);
  assert.equal(r.find('LANTERN')[0].verse,3);
  assert.deepEqual(r.find('zzzzzz'),[]);
  const address=r.select(3).address;
  r.toggle(); r.edit('Fictional guest draft');
  const blank=await r.open({...address,edition:'QB'});
  assert.equal(blank.address.verse,3);
  assert.equal(blank.chapter.verses[2].text,null);
  assert.throws(()=>r.edit('no'));assert.throws(()=>r.toggle());
  assert.equal(r.note(),'');assert.equal(r.marked(),false);
  await r.open(address);
  assert.equal(r.note(),'Fictional guest draft');assert.equal(r.marked(),true);
  assert.equal(values.size,0);
  r.clear();await r.open(address);
  assert.equal(r.note(),'');assert.deepEqual(r.bookmarks(),[]);
});

test('latest request wins despite a late response and network failure clears stale content', async()=>{
  const {reader,change}=fixture();
  let release,entered;
  const first=new Promise(resolve=>{ entered=resolve; });
  change(path=>path.endsWith('Harbor/1')?new Promise(resolve=>{ release=()=>resolve(payload(path)); entered(); }):payload(path));
  const delayed=reader.open(home);
  await first;
  await reader.open({...home,chapter:2});
  release();
  assert.equal(await delayed,null);
  assert.equal(reader.active().address.chapter,2);
  change(()=>{throw new Error('offline')});
  await assert.rejects(reader.open(home));
  assert.throws(()=>reader.toggle());
});

test('exact revision, digest, shape and explicit guest-only offline copy',async()=>{
  const {reader:r,requests,values,change}=fixture();
  await r.open(home);
  r.edit('Fictional note only'); r.toggle();r.saveCopy();
  assert.equal(values.size,1);
  const [[key,copy]]=values;
  assert.deepEqual(JSON.parse(copy),payload('/api/v1/chapters/QA/Harbor/1'));
  const count=requests.length;
  assert.equal((await r.open(home,true)).saved,true);
  await assert.rejects(r.open({...home,edition:'QB'},true));
  assert.equal(requests.length,count);
  for(const field of ['catalog','pack','body','private']){
    change(path=>{
      const data=payload(path);
      if(field==='catalog') data.catalog_sha256='outdated';
      else if(data.verses){
        if(field==='pack') data.pack_sha256='wrong';
        if(field==='body') data.verses[0].text='unexpected';
        if(field==='private') data.account='synthetic';
      }
      return data;
    });
    await assert.rejects(r.open(home));
    assert.throws(()=>r.active());
    assert.equal(values.get(key),copy);
  }
  values.set(key,'{');
  await assert.rejects(r.open(home,true));
  assert.equal(values.get(key),'{');
  r.forgetCopy(home);assert.equal(values.size,0);
  const blocked=guestReader(async p=>Response.json(payload(p)),()=>{throw Error('blocked')});
  await blocked.open(home);assert.throws(()=>blocked.saveCopy());
  assert.equal(blocked.active().address.chapter,1);
});
