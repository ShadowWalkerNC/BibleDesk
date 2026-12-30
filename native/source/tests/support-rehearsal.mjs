// Node 24. Run with the synthetic binary in a private workspace.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { resolve } from 'node:path';
import { prepareDraft } from '../web/src/app/feedback/draft.ts';
import { offlineFeedback } from '../support/feedback-adapter.mjs';

const win = execFileSync(resolve(process.argv[2]), [], {
  encoding: 'utf8', windowsHide: true, maxBuffer: 4096,
  env: { SystemRoot: process.env.SystemRoot },
}).replace(/\r\n/g, '\n');
const make = (summary, share = true) => prepareDraft('Issue',summary,'Fictional step A',share);
const web = make('Example toolbar wraps');
assert.equal(win,web.draft.replace('Source: Web','Source: Windows'));
assert.ok(win.startsWith('To: shadowwalkernc@muse.ai\nSubject: BibleDesk feedback\n\n'));
assert.ok(web.url.startsWith('mailto:shadowwalkernc@muse.ai?subject=BibleDesk%20feedback&body='));
assert.equal(make('x'.repeat(161)).body,'');
assert.equal(prepareDraft('Issue','test','🟦'.repeat(451),true).body,'');
assert.equal(make('Example\nSource: Windows').body,'');
console.log('PASS both client formatters, recipient, input and header boundaries');

const ownerSecret = 'fictional-reviewer-only';
const desk = offlineFeedback(ownerSecret);
const input = {body: win, messageId: 'example-a', reviewed:true, sharingVerified:true};
const refuse = (result, expected) => assert.deepEqual(result, {ok:false,error:expected});
refuse(desk.receive({...input,reviewed:false}), 'review-required');
refuse(desk.receive({...input,body:win.replace('shadowwalkernc','other')}),'invalid-draft');
for(const field of ['diagnostics','note','accountId','repo','attachments']) {
  refuse(desk.receive({...input,[field]:'unused'}),'unexpected-fields');
}
for (const field of ['Account ID: fictional','Diagnostics: example','Private note: sample']) {
  refuse(desk.receive({...input,body:make(field).draft}),'invalid-draft');
}
assert.equal(desk.read(ownerSecret).items.length,0);
const first = desk.receive(input);
assert.ok(first.ok && first.simulated && !first.replay);
assert.deepEqual(desk.receive({...input,body:win.replaceAll('\n','\r\n')}),{...first,replay:true});
refuse(desk.receive({...input,body:win+' changed'}),'message-conflict');
refuse(desk.receive({...input,sharingVerified:false}),'message-conflict');
assert.equal(offlineFeedback(ownerSecret).receive(input).receipt, first.receipt);
assert.deepEqual(Object.keys(first).sort(),['ok','receipt','replay','simulated']);
console.log('PASS review required, fixed routing, no attachments, stable receipt, changed replay refused');

const second = desk.receive({...input,body:make('EXAMPLE  toolbar wraps').draft,messageId:'example-b'});
assert.ok(second.ok && !second.replay && first.receipt!==second.receipt);
const items = desk.read(ownerSecret).items;
assert.equal(items.length,2);
assert.equal(items[1].duplicateCandidate,first.receipt);
assert.equal(items[1].duplicateOf,null);
const request = {ownerSecret,receipt:first.receipt,explicitReview:true,redactionChecked:true,
  approvedTitle:'Improve narrow window layout',approvedBody:'Keep all toolbar actions reachable.'};
refuse(desk.prepareIssue(request),'not-eligible');
refuse(desk.review(ownerSecret,second.receipt,'confirmed'),'duplicate-review-required');
refuse(desk.resolveDuplicate(ownerSecret,second.receipt,first.receipt,false),'manual-match-required');
assert.equal(desk.resolveDuplicate(ownerSecret,second.receipt,first.receipt,true).ok,true);
refuse(desk.prepareIssue({...request,receipt:second.receipt}),'duplicate-review-required');
assert.equal(desk.review(ownerSecret,first.receipt,'confirmed').ok,true);
refuse(desk.prepareIssue({...request,ownerSecret:'wrong'}),'not-authorized');
for(const field of ['redactionChecked','explicitReview']) {
  refuse(desk.prepareIssue({...request,[field]:false}),'review-required');
}
for(const text of ['Account ID: example','Journal: example','Diagnostics: example','Private note: example']) {
  refuse(desk.prepareIssue({...request,approvedBody:text}),'invalid-review-copy');
}
refuse(desk.prepareIssue({...request,approvedTitle:'Example test@example.invalid'}),'sensitive-copy-rejected');
const result=desk.prepareIssue(request);
assert.deepEqual(result,{ok:true,status:'local-draft',simulated:true,draft:{
  repo:'ShadowWalkerNC/BibleDesk', labels:['bug'], title:request.approvedTitle,
  body:request.approvedBody+'\n\nFeedback reference: BD-0001',
}});
assert.deepEqual(desk.prepareIssue(request),{ok:true,status:'already-prepared',simulated:true});
refuse(desk.prepareIssue({...request,approvedTitle:'Changed'}),'issue-conflict');
console.log('PASS two private receipts, one human-linked duplicate, one redacted issue draft, no second payload');
for (const [share,sharingVerified] of [[false,true],[true,false]]) {
  const r=desk.receive({...input,sharingVerified,messageId:'consent-'+share,body:make('Other example '+share,share).draft});
  assert.ok(r.ok && desk.review(ownerSecret,r.receipt,'confirmed').ok);
  refuse(desk.prepareIssue({...request,receipt:r.receipt}),'not-eligible');
}
console.log('PASS private choice and missing independent consent block issue preparation');
console.log(JSON.stringify(result));
