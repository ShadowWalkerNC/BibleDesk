// Real local HTTP fixture, synthetic messages and keys only. No GitHub.
import assert from 'node:assert/strict';
import { randomBytes } from 'node:crypto';
import { createServer } from 'node:http';
import { once } from 'node:events';
import { readdirSync, readFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { createFeedbackJournal, reopenFeedbackJournal } from '../support/feedback-journal.mjs';
import { offlineFeedback } from '../support/feedback-adapter.mjs';
import { submitReviewedIssue, reconcileReviewedIssue } from '../support/issue-reconciliation.mjs';
import { prepareDraft } from '../web/src/app/feedback/draft.ts';

const root=resolve(process.argv[2]);
const key=randomBytes(32).toString('hex');
const issues=[];
let creates=0, lookups=0, loseResponse=true, hideLookup=false, duplicateLookup=false, corruptLookup=false;
const repo='ShadowWalkerNC/BibleDesk';
const server=createServer(async(req,res)=>{
  try {
    assert.equal(req.method,'POST');
    let text='';for await(const chunk of req){text+=chunk;assert.ok(text.length<8192);}
    const data=JSON.parse(text);
    if(req.url==='/create'){
      creates++;
      assert.deepEqual(Object.keys(data).sort(),['body','labels','repo','title']);
      assert.equal(data.repo,repo);
      assert.match(data.body,/<!-- bibledesk-feedback:v1:[a-f0-9]{64} -->$/);
      assert.ok(!JSON.stringify(data).includes('fixture-message-id'));
      const issue={...data,number:100+creates};
      issues.push(issue); // fixture commit succeeds even when response disappears
      if(loseResponse){res.destroy();return;}
      res.end(JSON.stringify(issue));
    } else if(req.url==='/lookup'){
      lookups++;
      assert.match(data.marker,/^[a-f0-9]{64}$/);
      let result=hideLookup?[]:issues.filter(x=>x.body.endsWith('<!-- bibledesk-feedback:v1:'+data.marker+' -->'));
      if(duplicateLookup&&result.length)result=[result[0],{...result[0],number:999}];
      if(corruptLookup&&result.length)result=[{...result[0],title:'Different reviewed copy'}];
      res.end(JSON.stringify(result));
    } else {res.statusCode=404;res.end();}
  } catch {res.statusCode=400;res.end();}
});
server.listen(0,'127.0.0.1');
await once(server,'listening');
const base='http://127.0.0.1:'+server.address().port;
async function call(path,data){
  const res=await fetch(base+path,{method:'POST',headers:{'content-type':'application/json'},body:JSON.stringify(data),redirect:'error',signal:AbortSignal.timeout(3000)});
  assert.equal(res.status,200);
  return res.json();
}
const transport={findExact:marker=>call('/lookup',{marker}),create:payload=>call('/create',payload)};
const input=(summary,id,share=true)=>({body:prepareDraft('Issue',summary,'Fictional private note body without identifiers.',share).draft,
  messageId:id,reviewed:true,sharingVerified:share});
const approved=(receipt)=>({ownerSecret:key,receipt,approvedTitle:'Fit the example control',approvedBody:'Keep the sample actions visible.',explicitReview:true,redactionChecked:true,explicitSubmit:true});
let desk;
try {
  desk=createFeedbackJournal(root,key);
  const firstInput=input('Fictional layout report','fixture-message-id-1');
  const first=desk.receive(firstInput);
  assert.ok(first.ok&&desk.review(key,first.receipt,'confirmed').ok);
  const request=approved(first.receipt);
  assert.equal((await submitReviewedIssue(desk,request,transport)).error,'prepare-reviewed-copy-first');
  assert.equal(desk.prepareIssue(request).status,'local-draft');
  assert.equal((await submitReviewedIssue(desk,{...request,explicitSubmit:false},transport)).error,'explicit-submit-required');
  assert.equal((await submitReviewedIssue(desk,{...request,approvedBody:'Changed copy'},transport)).error,'issue-conflict');
  assert.equal((await submitReviewedIssue(offlineFeedback(key),request,transport)).status,'no-private-transport');
  assert.equal(creates,0);
  console.log('PASS explicit independent preparation and submit approval; exact reviewed copy; durable-only');

  const firstResult=await submitReviewedIssue(desk,request,transport);
  assert.equal(firstResult.status,'delivery-unknown');
  assert.equal(creates,1);
  assert.equal(desk.deliveryStatus(key,first.receipt).status,'reserved');
  assert.equal(desk.review(key,first.receipt,'declined').error,'delivery-already-reserved');
  const directory=desk.directory;desk.close();
  desk=reopenFeedbackJournal(directory,key);
  assert.equal(desk.receive(firstInput).replay,true);
  assert.equal((await submitReviewedIssue(desk,request,transport)).status,'delivery-unknown');
  assert.equal(creates,1);
  hideLookup=true;
  assert.equal((await reconcileReviewedIssue(desk,key,first.receipt,transport)).status,'delivery-unknown');
  assert.equal(creates,1);
  hideLookup=false;duplicateLookup=true;
  assert.equal((await reconcileReviewedIssue(desk,key,first.receipt,transport)).status,'reconciliation-required');
  duplicateLookup=false;corruptLookup=true;
  assert.equal((await reconcileReviewedIssue(desk,key,first.receipt,transport)).status,'reconciliation-required');
  corruptLookup=false;
  const reconciled=await reconcileReviewedIssue(desk,key,first.receipt,transport);
  assert.equal(reconciled.status,'confirmed');
  assert.equal(reconciled.number,101);
  assert.equal(creates,1);
  assert.equal(desk.recordDelivery(key,first.receipt,{...issues[0],number:777}).error,'issue-observation-conflict');
  assert.equal((await submitReviewedIssue(desk,request,transport)).number,101);
  assert.equal(creates,1);
  console.log('PASS real HTTP committed create with lost response; reopen, no second create, no-match/ambiguous/mismatch held, exact receipt confirmed');

  const privateInput=input('Private report','fixture-message-id-2',false);
  const privateRow=desk.receive(privateInput);
  assert.ok(privateRow.ok&&desk.review(key,privateRow.receipt,'confirmed').ok);
  assert.equal(desk.prepareIssue(approved(privateRow.receipt)).error,'not-eligible');
  const next=desk.receive(input('Other supplied report','fixture-message-id-3'));
  assert.ok(next.ok&&desk.review(key,next.receipt,'confirmed').ok);
  assert.equal(desk.prepareIssue({...approved(next.receipt),approvedBody:'token: fictional-demo'}).error,'sensitive-copy-rejected');
  assert.equal(desk.prepareIssue(approved(next.receipt)).status,'local-draft');
  loseResponse=false;
  const done=await submitReviewedIssue(desk,approved(next.receipt),transport);
  assert.equal(done.status,'confirmed');assert.equal(done.number,102);assert.equal(creates,2);
  const newest=desk.directory;desk.close();
  desk=reopenFeedbackJournal(newest,key);
  assert.equal((await reconcileReviewedIssue(desk,key,next.receipt,transport)).number,102);
  assert.equal(creates,2);
  assert.equal(desk.deliveryStatus('wrong',next.receipt).error,'not-authorized');
  for(const name of readdirSync(newest)){
    const bytes=readFileSync(join(newest,name));
    for(const marker of [key,firstInput.messageId,'fixture-message-id-2','Fictional layout report','Other supplied report','Fictional private note body without identifiers.','Fit the example control','Keep the sample actions visible.']){
      for(const encoding of ['utf8','utf16le'])assert.equal(bytes.includes(Buffer.from(marker,encoding)),false);
    }
  }
  assert.equal(issues.length,2);assert.ok(lookups>=5);
  console.log('PASS private consent and sensitive copy denied; confirmed second distinct synthetic issue; receipt survives reopen; no raw feedback/key on disk');
} finally {
  desk?.close();
  server.closeAllConnections();
  await new Promise(resolve=>server.close(resolve));
}
