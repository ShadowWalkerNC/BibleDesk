// Local rehearsal only. No mailbox, HTTP listener, GitHub client or PR creator.
// Accept only the exact reviewed copy plus a stable, transport-issued message ID.
// A mail body is editable, so it cannot by itself authorize a public issue.
import { createHash, createHmac } from 'node:crypto';
import { createIntake } from './feedback-intake.mjs';
import { createMockIssueAdapter, REPO } from './github-mock.mjs';

const copyHeader = 'To: shadowwalkernc@muse.ai\nSubject: BibleDesk feedback\n\n';
const labels = new Map([
  ['Issue', 'bug'], ['Idea', 'enhancement'], ['Praise', 'praise'], ['Question', 'discussion'],
]);
const privateField = /\b(?:(?:account|user|device|session)[ _-]?id|diagnostics?|journal|private notes?|prayer requests?)\s*[:=]/i;
const invalid = /[\u0000-\u0009\u000b-\u001f\u007f-\u009f\u2028-\u202e\u2066-\u2069\ud800-\udfff]/u;
const refuse = error => ({ ok: false, error });
const hash = value => createHash('sha256').update(value).digest('hex');

export function parseDraft(body) {
  if (typeof body !== 'string' || body.length > 2400) return null;
  const normalized = body.replace(/\r\n/g, '\n');
  if (!normalized.startsWith(copyHeader)) return null;
  const text = normalized.slice(copyHeader.length);
  if (invalid.test(text) || privateField.test(text)) return null;
  const match = /^BibleDesk feedback v1\nSource: (Windows|Web)\nTopic: (Issue|Idea|Praise|Question)\nRedacted public issue: (Yes|No)\nSummary: ([^\n]{1,160})(?:\n\n([\s\S]{1,900}))?$/.exec(text);
  if (!match) return null;
  const [, channel, topic, share, summary, details = ''] = match;
  if (!summary.trim() || summary !== summary.trim() || details !== details.trim()) return null;
  return {
    project: 'bibledesk', source: channel === 'Windows' ? 'app' : 'web',
    summary: '[' + topic + '] ' + summary, details, contactOptIn: false, shareOptIn: share === 'Yes',
  };
}

// Use one instance for both drafts. The existing intake owns the private queue.
// The optional QA journal supplies sanitized records. No delivery or publishing.
export function offlineFeedback(ownerSecret, items = []) {
  if (REPO !== 'ShadowWalkerNC/BibleDesk') throw Error('unexpected-project');
  const intake = createIntake({ ownerSecret, items });
  const mockIssues = createMockIssueAdapter({ intake, items });

  function receive(input) {
    if (!input || typeof input !== 'object' || Array.isArray(input) ||
        Object.keys(input).some(k => !['body','messageId','reviewed','sharingVerified'].includes(k)))
      return refuse('unexpected-fields');
    const { body, messageId, reviewed, sharingVerified = false } = input;
    if (reviewed !== true) return refuse('review-required');
    if (typeof messageId !== 'string' || !/^[A-Za-z0-9._-]{1,128}$/.test(messageId))
      return refuse('transport-id-required');
    const data = parseDraft(body);
    if (!data) return refuse('invalid-draft');
    data.shareOptIn = data.shareOptIn && sharingVerified === true;
    // Neither the provider ID nor private text appears in the response.
    const key = hash(messageId);
    const digest = hash(JSON.stringify([body.replace(/\r\n/g, '\n'), data.shareOptIn]));
    const result = intake.submit({ ...data, sourceMessageId: key, digest });
    if (!result.ok) return refuse(result.error);
    return { ok: true, simulated: true, receipt: result.receipt, replay: result.duplicate };
  }

  // Separate trusted owner-only Discord projection. The ordinary app/web
  // envelope parser cannot claim this source. No Discord user/message ID or
  // queue row is accepted; only opaque event digest and reviewed copy.
  function receiveDiscord(input) {
    if (!input || typeof input!=='object' || Array.isArray(input) ||
        Object.keys(input).some(k=>!['ownerSecret','sourceKey','topic','reviewedSummary','explicitReview','redactionChecked','sharingVerified'].includes(k)))
      return refuse('unexpected-fields');
    if (!intake.read(input.ownerSecret).ok) return refuse('not-authorized');
    if (input.explicitReview!==true||input.redactionChecked!==true||input.sharingVerified!==true)
      return refuse('review-and-sharing-required');
    if (typeof input.sourceKey!=='string'||!/^[a-f0-9]{64}$/.test(input.sourceKey)||
        !['Issue','Idea'].includes(input.topic)||typeof input.reviewedSummary!=='string'||
        !input.reviewedSummary.trim()||input.reviewedSummary.length>160||
        input.reviewedSummary!==input.reviewedSummary.trim()||input.reviewedSummary.includes('\n')||
        invalid.test(input.reviewedSummary)||privateField.test(input.reviewedSummary))
      return refuse('invalid-discord-review-copy');
    const data={project:'bibledesk',source:'discord',summary:'['+input.topic+'] '+input.reviewedSummary,
      details:'',contactOptIn:false,shareOptIn:true};
    const digest=hash(JSON.stringify([data.source,input.sourceKey,data.summary,data.shareOptIn]));
    const result=intake.submit({...data,sourceMessageId:input.sourceKey,digest});
    return result.ok?{ok:true,simulated:true,receipt:result.receipt,replay:result.duplicate}:refuse(result.error);
  }

  function resolveDuplicate(ownerSecret, receipt, canonical, explicitlyMatched) {
    if (explicitlyMatched !== true) return refuse('manual-match-required');
    return intake.linkDuplicate(ownerSecret, receipt, canonical);
  }

  function reviewIssueCopy({ ownerSecret, receipt, approvedTitle, approvedBody, explicitReview, redactionChecked } = {}) {
    const view = intake.read(ownerSecret);
    if (!view.ok) return refuse('not-authorized');
    const matches = view.items.filter(item => item.receipt === receipt);
    if (matches.length !== 1) return refuse('unknown-or-ambiguous');
    const item = matches[0];
    if (item.duplicateOf || item.duplicateCandidate) return refuse('duplicate-review-required');
    if (item.needsCopy) return refuse('copy-required');
    const label = labels.get(/^\[(\w+)\] /.exec(item.summary)?.[1]);
    if (!label || !item.shareOptIn || item.status !== 'confirmed') return refuse('not-eligible');
    // Never auto-fill from private text. Human review still has to catch names or identifying prose.
    for (const text of [approvedTitle, approvedBody]) {
      if (typeof text !== 'string' || text.length > 2000 || invalid.test(text) || privateField.test(text))
        return refuse('invalid-review-copy');
    }
    if (approvedTitle.includes('\n')) return refuse('invalid-review-copy');
    return {ok:true, request:{ ownerSecret, receipt, label, approvedTitle, approvedBody, explicitReview, redactionChecked }};
  }

  function prepareIssue(input = {}) {
    const reviewed = reviewIssueCopy(input);
    if (!reviewed.ok) return reviewed;
    const result = mockIssues.file(reviewed.request);
    if (!result.ok) return refuse(result.error);
    // Never return a draft twice, including after a restart. The mock has no external side effects.
    if (result.duplicate) return { ok: true, status: 'already-prepared', simulated: true };
    const {repo, title, body} = result.payload;
    return { ok: true, status: 'local-draft', simulated: true, draft: { repo, labels: [...result.payload.labels], title, body } };
  }

  // A separate, explicit approval reserves exactly one potential external
  // attempt. Only exact reviewed copy previously prepared can be reserved.
  // The journal commits before yielding the one-shot payload to its caller.
  const deliveryCopy = p => ({repo:p.repo, labels:p.labels, title:p.title, body:p.body});
  const deliveryDigest = p => hash(JSON.stringify(deliveryCopy(p)));
  const markerFor = row => createHmac('sha256', ownerSecret)
    .update('BibleDesk/support/issue/v1\0').update(row.source+'\0'+row.sourceKey).digest('hex');
  const markerLine = marker => '\n\n<!-- bibledesk-feedback:v1:'+marker+' -->';
  const statusView = row => ({ok:true,status:row.delivery.state,
    marker:row.delivery.marker, number:row.delivery.number, simulated:true});

  function reserveDelivery(input = {}) {
    if (input.explicitSubmit !== true) return refuse('explicit-submit-required');
    const reviewed = reviewIssueCopy(input);
    if (!reviewed.ok) return reviewed;
    const verified = mockIssues.reviewCopy(reviewed.request);
    if (!verified.ok) return refuse(verified.error);
    const row=items.find(i=>i.receipt===input.receipt);
    if (!row.prepared || row.prepared !== verified.digest) return refuse('prepare-reviewed-copy-first');
    if (row.delivery) return statusView(row); // absolutely no second payload
    if (verified.payload.body.includes('<!-- bibledesk-feedback:')) return refuse('invalid-review-copy');
    const marker=markerFor(row);
    const payload=deliveryCopy({...verified.payload,body:verified.payload.body+markerLine(marker)});
    row.delivery={state:'reserved',marker,digest:deliveryDigest(payload),number:null};
    return {ok:true,status:'ready-once',marker,payload,simulated:true};
  }

  function deliveryStatus(secret, receipt) {
    if (!intake.read(secret).ok) return refuse('not-authorized');
    const row=items.find(i=>i.receipt===receipt);
    if (!row?.delivery) return refuse('not-reserved');
    return statusView(row);
  }

  // This trusted adapter receives one exact observed issue, never a naked
  // number or a title-only match. Store no issue text or URLs.
  function recordDelivery(secret, receipt, observed) {
    if (!intake.read(secret).ok) return refuse('not-authorized');
    const row=items.find(i=>i.receipt===receipt);
    if (!row?.delivery) return refuse('not-reserved');
    if (!observed || typeof observed !== 'object' ||
        Object.keys(observed).some(k=>!['repo','labels','title','body','number'].includes(k)) ||
        observed.repo!==REPO || !Number.isSafeInteger(observed.number) || observed.number<=0 ||
        !Array.isArray(observed.labels) || observed.labels.length!==1 ||
        typeof observed.title!=='string' || observed.title.length>120 ||
        typeof observed.body!=='string' || observed.body.length>2400 ||
        !observed.body.endsWith(markerLine(row.delivery.marker)) ||
        deliveryDigest(observed)!==row.delivery.digest)
      return refuse('issue-observation-mismatch');
    if (row.delivery.state==='confirmed') return row.delivery.number===observed.number
      ? statusView(row) : refuse('issue-observation-conflict');
    if (row.delivery.state!=='reserved') return refuse('not-reserved');
    row.delivery={...row.delivery,state:'confirmed',number:observed.number};
    return statusView(row);
  }

  return { receive, receiveDiscord, read: intake.read, review: intake.review, resolveDuplicate, prepareIssue,
    reserveDelivery, deliveryStatus, recordDelivery };
}
