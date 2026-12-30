// Mock-only GitHub handoff. No network, tokens, child processes, actual filing.
import { createHash } from 'node:crypto';
const ALLOWED = new Set(['bug','enhancement','praise','discussion']);
export const REPO = 'ShadowWalkerNC/BibleDesk';
export function createMockIssueAdapter({intake,items}={}) {
  if (!intake || typeof intake.read !== 'function') throw Error('intake-required');
  const reviewCopy = ({ownerSecret,receipt,label,approvedTitle,approvedBody,explicitReview,redactionChecked}={}) => {
    const r=intake.read(ownerSecret);
    if (!r.ok) return {ok:false,error:'not-authorized'};
    const item=r.items.find(x=>x.receipt===receipt);
    if (!item || item.project!=='bibledesk' || item.duplicateOf || item.shareOptIn!==true || item.status!=='confirmed') return {ok:false,error:'not-eligible'};
    if(explicitReview!==true || redactionChecked!==true || !ALLOWED.has(label) || typeof approvedTitle!=='string' || !approvedTitle.trim() || approvedTitle.length>120 || typeof approvedBody!=='string' || !approvedBody.trim() || approvedBody.length>2000) return {ok:false,error:'review-required'};
    // Never interpolate untrusted receipt text. Separate manually reviewed copy only.
    const danger = /(?:[\w.%+-]+@[\w.-]+\.[a-z]{2,}|\b(?:token|password|secret|api[_-]?key)\s*[:=]|\bgh[pousr]_[a-z0-9]{8,}|\bBearer\s+\S{8,}|\+?\d[\d(). -]{5,}\d)/i;
    if(danger.test(approvedTitle)||danger.test(approvedBody)) return {ok:false,error:'sensitive-copy-rejected'};
    const key=`${REPO}/${item.issueId}`;
    const payload={repo:REPO,labels:[label],title:approvedTitle,body:`${approvedBody}\n\nFeedback reference: ${item.issueId}`,idempotencyKey:key,mockOnly:true};
    const row = items.find(i => i.receipt === receipt);
    const digest = createHash('sha256').update(JSON.stringify(payload)).digest('hex');
    if (row.prepared && row.prepared !== digest) return {ok:false,error:'issue-conflict'};
    return {ok:true,payload,digest};
  };
  const file = request => {
    const result=reviewCopy(request);
    if (!result.ok) return result;
    const row=items.find(i=>i.receipt===request.receipt);
    if (row.prepared) return {ok:true,duplicate:true};
    row.prepared=result.digest;
    return {ok:true,duplicate:false,payload:result.payload};
  };
  return {file,reviewCopy};
}
