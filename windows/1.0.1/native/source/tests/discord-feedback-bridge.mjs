// Private exact gateway source and support ledger, local HTTP only.
import assert from 'node:assert/strict';
import { createServer } from 'node:http';
import { once } from 'node:events';
import { randomBytes } from 'node:crypto';
import { readFileSync, readdirSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import { createFeedbackJournal,reopenFeedbackJournal } from '../support/feedback-journal.mjs';
import { stageReviewedDiscordFeedback } from '../support/discord-feedback-bridge.mjs';
import { submitReviewedIssue,reconcileReviewedIssue } from '../support/issue-reconciliation.mjs';
assert.ok(process.argv[2]&&process.argv[3],'usage: node tests/discord-feedback-bridge.mjs <empty-qa-dir> <verified-pilot-source-root>');
const pilot=resolve(process.argv[3]);
const {Queue,githubDraft}=await import(pathToFileURL(join(pilot,'src/bot.mjs')));
const {adaptInteraction,guildCommands,GUILD_ID,ALLOWED_CHANNELS,INTENTS}=await import(pathToFileURL(join(pilot,'src/gateway-adapter.mjs')));
const root=resolve(process.argv[2]), key=randomBytes(32).toString('hex');
const file=join(root,'queue.json');
let queue=new Queue(file),desk=createFeedbackJournal(root,key);
const channel=[...ALLOWED_CHANNELS][0], ownerRoleId='qa-owner';
const base={type:2,guild_id:GUILD_ID,channel_id:channel,member:{roles:[],user:{id:'fictional-sender-do-not-export'}}};
const make=(id,kind,summary,share)=>({...base,id,data:{name:kind,options:[{name:'summary',value:summary},...(share===undefined?[]:[{name:'share_public',value:share}])]}});
const dispatch=d=>adaptInteraction(d,{queue,ownerRoleId});
const raw='Fictional original long complaint';
let creates=0,issues=[];
const server=createServer(async(req,res)=>{
 try {
  let s='';for await(const b of req){s+=b;assert.ok(s.length<8192);}
  const data=JSON.parse(s);
  assert.equal(req.method,'POST');
  if(req.url==='/lookup'){
   res.end(JSON.stringify(issues.filter(x=>x.body.endsWith('<!-- bibledesk-feedback:v1:'+data.marker+' -->'))));
  }else if(req.url==='/create'){
   creates++;assert.equal(data.repo,'ShadowWalkerNC/BibleDesk');
   assert.ok(!JSON.stringify(data).includes(raw));
   assert.ok(!JSON.stringify(data).includes(base.member.user.id));
   assert.ok(!JSON.stringify(data).includes('100000000000000001'));
   issues.push({...data,number:111});
   res.destroy(); // successful fixture commit without acknowledgement
  }else{res.statusCode=404;res.end();}
 }catch{res.statusCode=400;res.end();}
});
server.listen(0,'127.0.0.1');await once(server,'listening');
const url='http://127.0.0.1:'+server.address().port;
const call=async(path,data)=>{
 const reply=await fetch(url+path,{method:'POST',headers:{'content-type':'application/json'},body:JSON.stringify(data),redirect:'error',signal:AbortSignal.timeout(3000)});
 assert.equal(reply.status,200);return reply.json();
};
const transport={findExact:marker=>call('/lookup',{marker}),create:payload=>call('/create',payload)};
try {
 assert.equal(INTENTS,1);
 for(const c of guildCommands.filter(c=>['queue','review','report'].includes(c.name)))assert.equal(c.default_member_permissions,'0');
 assert.equal(dispatch({...base,guild_id:'wrong',data:{name:'status'}}),null);
 assert.match(dispatch({...base,channel_id:'outside',data:{name:'status'}}).data.content,/BibleDesk or feedback/);
 assert.match(dispatch({...base,data:{name:'queue'}}).data.content,/Owner role required/);
 assert.match(dispatch({...base,data:{name:'status'}}).data.content,/BibleDesk/);
 for(const c of guildCommands.filter(c=>['bug','suggest'].includes(c.name))){
  assert.equal(c.options.find(o=>o.name==='share_public').type,5);
  assert.equal(c.options.find(o=>o.name==='share_public').required,false);
 }
 assert.ok(!guildCommands.find(c=>c.name==='ticket').options.some(o=>o.name==='share_public'));
 const opted=make('100000000000000001','bug',raw,true);
 const result=dispatch(opted);
 assert.equal(result.data.flags,64);assert.match(result.data.content,/Queued/);
 assert.match(dispatch(opted).data.content,/Duplicate/);
 assert.match(dispatch(make(opted.id,'bug',raw,false)).data.content,/Changed interaction replay rejected/);
 assert.match(dispatch(make('100000000000000002','suggest','Other sample idea')).data.content,/Queued/);
 assert.match(dispatch(make('100000000000000003','ticket','Private support request')).data.content,/Queued/);
 assert.match(dispatch(make('100000000000000004','bug','Private notes: secret sample',true)).data.content,/rejected/);
 assert.match(dispatch(make('100000000000000005','ticket','Do not share',true)).data.content,/rejected/);
 assert.match(dispatch(make('bad-id','bug','Missing identity',true)).data.content,/rejected/);
 assert.equal(queue.items.length,3);
 const rows=queue.items;
 assert.equal(rows[0].shareOptIn,true);assert.equal(rows[1].shareOptIn,false);assert.equal(rows[2].shareOptIn,false);
 assert.ok(!readFileSync(file,'utf8').includes(base.member.user.id));
 assert.ok(!readFileSync(file,'utf8').includes(opted.id));
 assert.equal(githubDraft(rows[0]).error,'use-reviewed-support-bridge');
 console.log('PASS actual Gateway adapter: same guild/channel/owner/intents, optional independent consent, stable replay, no raw sender/event ID, invalid/ticket option denied');

 const args=row=>({queue,desk,ownerSecret:key,queueId:row.id,reviewedSummary:'Reviewed sample layout',explicitReview:true,redactionChecked:true});
 assert.equal(stageReviewedDiscordFeedback({...args(rows[0]),ownerSecret:'wrong'}).error,'not-authorized');
 assert.equal(stageReviewedDiscordFeedback({...args(rows[0]),explicitReview:false}).error,'review-required');
 assert.equal(stageReviewedDiscordFeedback(args(rows[1])).error,'independent-sharing-required');
 assert.equal(stageReviewedDiscordFeedback(args(rows[2])).error,'independent-sharing-required');
 const old={id:'legacy',project:'bibledesk',kind:'bug',status:'pending',summary:'Old private row',user:'legacy-user'};
 assert.equal(stageReviewedDiscordFeedback({...args(old),queue:{items:[old]}}).error,'independent-sharing-required');
 assert.equal(stageReviewedDiscordFeedback({...args(rows[0]),reviewedSummary:'Diagnostics: private data'}).error,'invalid-discord-review-copy');
 const staged=stageReviewedDiscordFeedback(args(rows[0]));
 assert.ok(staged.ok&&!staged.replay);
 const replay=stageReviewedDiscordFeedback(args(rows[0]));assert.equal(replay.receipt,staged.receipt);assert.equal(replay.replay,true);
 assert.equal(stageReviewedDiscordFeedback({...args(rows[0]),reviewedSummary:'Different reviewed text'}).error,'message-conflict');
 const view=desk.read(key).items[0];assert.equal(view.source,'discord');assert.equal(view.summary,'[Issue] Reviewed sample layout');
 assert.ok(!JSON.stringify(view).includes(raw));assert.ok(!JSON.stringify(view).includes(base.member.user.id));
 assert.ok(desk.review(key,staged.receipt,'confirmed').ok);
 const request={ownerSecret:key,receipt:staged.receipt,approvedTitle:'Reviewed layout issue',approvedBody:'Make the sample controls visible.',explicitReview:true,redactionChecked:true,explicitSubmit:true};
 assert.equal(desk.prepareIssue(request).status,'local-draft');
 console.log('PASS legacy/missing consent and private ticket held; owner sanitized projection only; one stable Discord receipt and changed replay refused');

 assert.equal((await submitReviewedIssue(desk,request,transport)).status,'delivery-unknown');
 assert.equal(creates,1);
 const dir=desk.directory;desk.close();desk=reopenFeedbackJournal(dir,key);
 queue=new Queue(file);
 assert.equal(stageReviewedDiscordFeedback(args(queue.items[0])).replay,true);
 assert.equal((await submitReviewedIssue(desk,request,transport)).status,'delivery-unknown');
 assert.equal(creates,1);
 assert.equal((await reconcileReviewedIssue(desk,key,staged.receipt,transport)).number,111);
 assert.equal((await submitReviewedIssue(desk,request,transport)).number,111);
 assert.equal(creates,1);
 for(const name of readdirSync(dir)){
  const bytes=readFileSync(join(dir,name));
  for(const marker of [key,raw,base.member.user.id,opted.id,'Reviewed sample layout','Reviewed layout issue','Make the sample controls visible.']){
   assert.equal(bytes.includes(Buffer.from(marker)),false);
  }
 }
 console.log('PASS same durable issue pipeline: real local create response lost, reopen and reconcile exact issue, one create, no source or reviewed text in ledger');
} finally {
 desk.close();server.closeAllConnections();await new Promise(resolve=>server.close(resolve));
}
