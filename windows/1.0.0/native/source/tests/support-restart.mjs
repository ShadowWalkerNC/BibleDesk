// Run with Node 24 in a new private QA folder. No provider, real profile or key.
import assert from 'node:assert/strict';
import { randomBytes } from 'node:crypto';
import { spawnSync } from 'node:child_process';
import { readFileSync, readdirSync, existsSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { DatabaseSync } from 'node:sqlite';
import { createFeedbackJournal, reopenFeedbackJournal } from '../support/feedback-journal.mjs';
import { prepareDraft } from '../web/src/app/feedback/draft.ts';

const summary = 'Synthetic harbor footer';
const details = 'Private example violet';
const body = prepareDraft('Issue',summary,details,true).draft;
const input = {body,messageId:'fictional-transport-391',reviewed:true,sharingVerified:true};
const other = {...input,messageId:'fictional-transport-392',body:body.replace('Source: Web','Source: Windows')};
const title = 'Fit the sample reader footer';
const copy = 'Keep both example buttons visible.';
const approve = (ownerSecret,receipt) => ({ownerSecret,receipt,approvedTitle:title,approvedBody:copy,
  redactionChecked:true,explicitReview:true});
const unavailable={ok:false,error:'feedback-journal-unavailable'};
const file = dir=>join(dir,'review.sqlite');

if (process.argv[2]==='--child') {
  const {directory,key,stage}=JSON.parse(readFileSync(0,'utf8'));
  if(stage==='interrupt'){
    const db=new DatabaseSync(file(directory));
    db.exec("BEGIN IMMEDIATE; UPDATE ledger SET data='[]';");
    process.exit(31); // No commit.
  }
  const desk=reopenFeedbackJournal(directory,key);
  const a=desk.receive(input), b=desk.receive(other);
  assert.ok(a.ok && b.ok);
  if(stage==='decide'){
    assert.ok(!a.replay && !b.replay);
    assert.ok(desk.resolveDuplicate(key,b.receipt,a.receipt,true).ok);
    assert.ok(desk.review(key,a.receipt,'confirmed').ok);
    const declined=desk.receive({...input,messageId:'example-denied',body:body.replace(summary,'Other example')});
    assert.ok(desk.review(key,declined.receipt,'declined').ok);
  } else {
    assert.ok(a.replay && b.replay);
    const result=desk.prepareIssue(approve(key,a.receipt));
    assert.equal(result.status,'local-draft');
    assert.equal(result.draft.repo,'ShadowWalkerNC/BibleDesk');
    assert.equal(result.draft.title,title);
    assert.ok(!JSON.stringify(result).includes(details));
  }
  process.exit(0); // No explicit close or shutdown flush.
}

const root=resolve(process.argv[2]);
const key=randomBytes(32).toString('hex');
function child(directory, stage) {
  const result=spawnSync(process.execPath,[process.argv[1],'--child'],{
    input:JSON.stringify({directory,key,stage}),encoding:'utf8',timeout:10000,windowsHide:true,
    env:{SystemRoot:process.env.SystemRoot,TEMP:root,TMP:root}
  });
  assert.equal(result.status,stage==='interrupt'?31:0,result.stderr);
}
function noText(dir) {
  for(const name of readdirSync(dir)){
    const bytes=readFileSync(join(dir,name));
    for(const marker of [key,summary,details,input.messageId,other.messageId,title,copy,'shadowwalkernc','Other example']){
      for(const encoding of ['utf8','utf16le']) assert.equal(bytes.includes(Buffer.from(marker,encoding)),false);
    }
  }
}

const first=createFeedbackJournal(root,key);
const dir=first.directory;
first.close();
child(dir,'decide');
noText(dir);
assert.throws(()=>reopenFeedbackJournal(dir,randomBytes(32).toString('hex')),/journal-unavailable/);
const reopened=reopenFeedbackJournal(dir,key);
assert.equal(reopened.read('wrong').ok,false);
const [a,b,c]=reopened.read(key).items;
assert.deepEqual([a.status,b.status,c.status],['confirmed','duplicate','declined']);
assert.equal(b.duplicateOf,a.receipt);
assert.ok(a.needsCopy && !a.summary && !a.details);
assert.equal(reopened.prepareIssue(approve(key,a.receipt)).error,'copy-required');
assert.equal(reopened.receive({...input,body:body+' changed'}).error,'message-conflict');
assert.equal(reopened.receive({...input,sharingVerified:false}).error,'message-conflict');
reopened.close();
console.log('PASS separate process restored three decisions, owner binding, exact-copy requirement and conflict refusal');

child(dir,'prepare');
child(dir,'interrupt');
const recovered=reopenFeedbackJournal(dir,key);
assert.ok(recovered.read(key).items[0].prepared);
assert.ok(recovered.receive(input).replay);
assert.ok(recovered.receive(other).replay);
const request=approve(key,a.receipt);
assert.equal(recovered.prepareIssue({...request,approvedTitle:'Changed title'}).error,'issue-conflict');
assert.deepEqual(recovered.prepareIssue(request),{ok:true,status:'already-prepared',simulated:true});
assert.equal(recovered.prepareIssue(approve(key,b.receipt)).error,'duplicate-review-required');
assert.equal(recovered.read(key).items.length,3);
recovered.close();
noText(dir);
console.log('PASS interrupted write rolled back, no second issue payload after restart, no fixture plaintext in files');

const active=createFeedbackJournal(root,key);
const stale=reopenFeedbackJournal(active.directory,key);
const receipt=active.receive(input).receipt;
assert.deepEqual(stale.receive(other),unavailable);
assert.equal(active.read(key).items.length,1);
assert.ok(active.review(key,receipt,'confirmed').ok);
const db=new DatabaseSync(file(active.directory));
db.exec("CREATE TRIGGER fail_write BEFORE UPDATE ON ledger BEGIN SELECT RAISE(ABORT,'fixture fault'); END");
assert.deepEqual(active.prepareIssue(approve(key,receipt)),unavailable);
assert.deepEqual(active.read(key),unavailable);
db.close();
const check=reopenFeedbackJournal(active.directory,key);
assert.equal(check.read(key).items[0].prepared,false);
check.close();
noText(active.directory);
console.log('PASS stale writer refused, simulated save failure returned no payload and no prepared decision');

const fault=createFeedbackJournal(root,key);
fault.close();
const broken=new DatabaseSync(file(fault.directory));
broken.exec("UPDATE ledger SET tag=zeroblob(32)");
broken.close();
const bytes=readFileSync(file(fault.directory));
assert.throws(()=>reopenFeedbackJournal(fault.directory,key),/journal-unavailable/);
assert.deepEqual(readFileSync(file(fault.directory)),bytes);
assert.throws(()=>reopenFeedbackJournal(root,key),/journal-unavailable/);
assert.ok(!existsSync(file(root)));
console.log('PASS damaged and missing journals stay closed without reset or fallback');

// A nominally successful write must actually persist the intended state.
const reverted=createFeedbackJournal(root,key);
const prior=reverted.receive(input);
const faultDb=new DatabaseSync(file(reverted.directory));
faultDb.exec('CREATE TRIGGER undo_write AFTER UPDATE ON ledger BEGIN UPDATE ledger SET data=OLD.data,tag=OLD.tag WHERE id=1; END');
assert.deepEqual(reverted.review(key,prior.receipt,'confirmed'),unavailable);
faultDb.close();
const retained=reopenFeedbackJournal(reverted.directory,key);
assert.equal(retained.read(key).items[0].status,'pending');
assert.equal(retained.review(key,prior.receipt,'confirmed').error,'copy-required');
retained.close();
console.log('PASS silent write reversal detected before commit, pending review retained');
