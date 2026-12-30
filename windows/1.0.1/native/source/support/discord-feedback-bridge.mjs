// Explicit local owner review bridge for the existing BibleDesk gateway queue.
// Never scan Discord messages, send to Discord or read a token. The caller
// supplies exactly the already-authorized local queue handle and durable desk.
import { isDurableFeedbackJournal } from './feedback-journal.mjs';
const deny=error=>({ok:false,error});
export function stageReviewedDiscordFeedback({queue,desk,ownerSecret,queueId,reviewedSummary,explicitReview,redactionChecked}={}) {
  if (!isDurableFeedbackJournal(desk)||!desk.read(ownerSecret).ok) return deny('not-authorized');
  if (explicitReview!==true||redactionChecked!==true) return deny('review-required');
  if (!Array.isArray(queue?.items)||typeof queueId!=='string') return deny('invalid-queue-selection');
  const matches=queue.items.filter(row=>row?.id===queueId);
  if (matches.length!==1) return deny('unknown-or-ambiguous-queue-item');
  const row=matches[0];
  if (row.project!=='bibledesk'||row.status!=='pending'||row.source!=='discord-v1'||
      !['bug','suggest'].includes(row.kind)||row.shareOptIn!==true||
      typeof row.sourceKey!=='string'||!/^[a-f0-9]{64}$/.test(row.sourceKey))
    return deny('independent-sharing-required');
  // No raw queue summary, sender, raw interaction ID, contact or notes leave
  // this boundary. Reviewed summary must be independently written by owner.
  return desk.receiveDiscord({ownerSecret,sourceKey:row.sourceKey,
    topic:row.kind==='bug'?'Issue':'Idea',reviewedSummary,explicitReview:true,
    redactionChecked:true,sharingVerified:true});
}
