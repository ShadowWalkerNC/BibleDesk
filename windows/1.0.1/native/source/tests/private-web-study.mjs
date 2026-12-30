// Private loopback acceptance. Uses only the existing exact immutable approved pack.
// Usage: node tests/private-web-study.mjs <private-feature-exe> <ordinary-public-web-only-exe>
import assert from 'node:assert/strict';
import {spawn} from 'node:child_process';
import {once} from 'node:events';
import {createInterface} from 'node:readline';
import {readFileSync} from 'node:fs';
import {createHash} from 'node:crypto';
import {resolve} from 'node:path';

const raw=readFileSync(new URL('../baseline/src/data/bibles/web.json',import.meta.url));
const sha=createHash('sha256').update(raw).digest('hex').toUpperCase();
assert.equal(sha,'FD0F5DC56569DFC32153DDFE140F31188B1DB5581B35E2A350D6B9CE3314C731');
const module=JSON.parse(raw);
const manifestBytes=readFileSync(new URL('../public-web-manifest.json',import.meta.url));
const catalogSha=createHash('sha256').update(manifestBytes).digest('hex');
assert.equal(catalogSha,'c9fc56416944c936e9eae5624cd0e2f863f57fa18c1a0baf5b617ea71cff0a84');
const manifest=JSON.parse(manifestBytes);
const meta=manifest.editions[0];
const fixture=(book,chapter,verse)=>module.books.find(b=>b.book_name===book)?.chapters.find(c=>c.chapter===chapter)?.verses.find(v=>v.verse===verse)?.text;
const root='/api/v1/study/';
async function server(exe,check) {
 const child=spawn(resolve(exe),[],{env:{PATH:process.env.PATH,HOME:process.env.HOME,LANG:process.env.LANG},stdio:['ignore','pipe','pipe']});
 const closed=once(child,'close');const timeout=setTimeout(()=>child.kill(),30000);
 try {
  const [base]=await Promise.race([once(createInterface({input:child.stdout}),'line'),closed.then(()=>{throw Error('Service exited before bind')})]);
  assert.match(base,/^http:\/\/127\.0\.0\.1:\d+$/);
  await check((route,init={})=>fetch(new URL(route,base),{redirect:'error',credentials:'omit',signal:AbortSignal.timeout(4000),...init}));
 } finally {clearTimeout(timeout);child.kill();await closed;}
}
await server(process.argv[2],async send=>{
 const health=await (await send('/api/v1/health')).json();
 assert.equal(health.catalog_sha256,catalogSha);
 assert.deepEqual(health.editions,['WEB']);
 assert.equal(health.sync_routes,false);assert.equal(health.hosted_issuer,false);
 let checked=0;
 for(const [book,chapter,verse] of [['Genesis',1,1],['Psalms',23,1],['John',3,16],['1 John',1,1],['Revelation',22,21]]){
  const text=fixture(book,chapter,verse);
  assert.ok(text?.trim(),'Expected present exact source slot');
  const r=await send(root+['WEB',encodeURIComponent(book),chapter,verse].join('/'));
  assert.equal(r.status,200);assert.equal(r.headers.get('cache-control'),'no-store');
  const out=await r.json();
  assert.equal(out.api,'v1');assert.equal(out.scope,'private-web-study-review');
  assert.deepEqual(out.anchor,{edition:'WEB',book,chapter,verse,pack_sha256:sha,catalog_sha256:catalogSha});
  assert.equal(out.text,text);assert.equal(out.source.sha256,sha);assert.equal(out.source.title,meta.title);
  assert.equal(out.source.publisher_date,meta.publisher_date);assert.equal(out.source.source_url,meta.source_url);
  assert.equal(out.source.omission_notice,meta.omission_notice);assert.equal(out.source.license_context,meta.license_context);
  assert.deepEqual(out.links,[]);assert.equal(out.link_status,'no_verified_publisher_link_for_anchor');
  assert.equal(out.exercise.kind,'reader_observation');
  checked++;
 }
 let refused=0;
 for(const [path,status,init] of [
  ['ASV/John/3/16',404],['QA/John/3/16',404],['WEB/John/3/016',400],['WEB/John/03/16',400],
  ['WEB/John/3/0',400],['WEB/John/3/999',404],['WEB/john/3/16',404],['WEB/Nonexistent/1/1',404],
  ['WEB/Luke/17/36',404],['WEB/Acts/8/37',404],['WEB/Acts/15/34',404],['WEB/Acts/24/7',404],['WEB/Romans/16/25',404],
  ['WEB/John/3/16?note=private',400],['WEB/John/3/16',403,{headers:{Authorization:'Bearer fictional'}}],
  ['WEB/John/3/16',403,{headers:{Origin:'https://example.invalid'}}]
 ]) {
  const r=await send(root+path,init);assert.equal(r.status,status,path);
  const v=await r.json();assert.equal(Object.hasOwn(v,'text'),false);assert.equal(Object.hasOwn(v,'anchor'),false);
  refused++;
 }
 console.log('PASS '+checked+' actual verified WEB text anchors and source metadata; empty anchor honest; '+refused+' refusal gates');
 const bytes=readFileSync(new URL('../fixtures/publisher-web-crossrefs.json',import.meta.url));
 const indexHash=createHash('sha256').update(bytes).digest('hex');
 assert.equal(indexHash,'48e143c87d3fd20e76e1c9cb2075aff76d7120c5f61c7292de6eb924f9152b54');
 const index=JSON.parse(bytes);
 assert.equal(index.edition_sha256,sha.toLowerCase());assert.equal(index.catalog_sha256,catalogSha);
 assert.equal(index.edges.length,209);
 const groups=new Map(),textHash=text=>createHash('sha256').update(text.trim().split(/\s+/u).join(' ')).digest('hex');
 for(const edge of index.edges){
  const key=edge.origin.join('|');
  if(!groups.has(key))groups.set(key,[]);
  groups.get(key).push(edge);
 }
 let found=0;
 for(const [key,edges] of groups){
  const [book,chapter,verse]=edges[0].origin;
  const r=await send(root+['WEB',encodeURIComponent(book),chapter,verse].join('/'));
  assert.equal(r.status,200);
  const out=await r.json();
  assert.equal(out.link_status,'partial_publisher_links_admitted');assert.equal(out.link_index_sha256,indexHash);
  assert.equal(out.link_source.archive_sha256,index.source.archive_sha256);
  assert.equal(out.link_source.signature_key,index.source.signature_key);
  assert.equal(out.link_source.publisher,'eBible.org');assert.equal(out.link_source.rights_url,index.source.rights_url);
  assert.equal(out.text,fixture(book,chapter,verse));assert.equal(out.links.length,edges.length);
  for(const [i,e] of edges.entries()){
   const [b,c,v]=e.target;
   const link=out.links[i];
   assert.deepEqual(link.target,{edition:'WEB',book:b,chapter:c,verse:v,pack_sha256:sha});
   assert.equal(link.origin_text_sha256,textHash(fixture(book,chapter,verse)));
   assert.equal(link.target_text_sha256,textHash(fixture(b,c,v)));
   for(const field of ['source_member','source_member_sha256','literal_target','note_ordinal_in_verse','target_ordinal_in_note'])assert.equal(link[field],e[field]);
   found++;
  }
 }
 assert.equal(groups.size,183);assert.equal(found,209);
 console.log('PASS all 209 explicit publisher links across 183 real WEB origins, both endpoint text hashes and source note metadata');
});
await server(process.argv[3],async send=>{
 const r=await send(root+'WEB/John/3/16');assert.equal(r.status,404);
 assert.equal((await r.json()).error,'unknown_route');
 console.log('PASS ordinary WEB-only build lacks private study route');
});
