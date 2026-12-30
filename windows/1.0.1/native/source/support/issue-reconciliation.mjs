// Private adapter contract: there is deliberately NO GitHub client, URL,
// account lookup, token or default transport here. The only current caller
// is an isolated local HTTP fixture with an explicitly injected transport.
import { isDurableFeedbackJournal } from "./feedback-journal.mjs";
const unknown = () => ({ok:false,status:'delivery-unknown',simulated:true});
const mismatch = () => ({ok:false,status:'reconciliation-required',simulated:true});

// An empty or failed search is never evidence that a reserved create failed.
// Verify one exact correlated issue only; do not retry create after ambiguity.
async function lookup(desk, secret, receipt, marker, transport) {
  let matches;
  try { matches=await transport.findExact(marker); } catch { return unknown(); }
  if (!Array.isArray(matches) || matches.length>1) return mismatch();
  if (matches.length===0) return null;
  const result=desk.recordDelivery(secret,receipt,matches[0]);
  return result.ok ? result : mismatch();
}

export async function submitReviewedIssue(desk,input,transport) {
  if (!isDurableFeedbackJournal(desk) || !transport || typeof transport.findExact!=='function' || typeof transport.create!=='function')
    return {ok:false,status:'no-private-transport',simulated:true};
  const reserved=desk.reserveDelivery(input);
  if (!reserved.ok) return reserved;
  if (reserved.status!=='ready-once') {
    // Existing reservation, no payload, no second create.
    return reserved.status==='confirmed' ? reserved : unknown();
  }
  const {ownerSecret,receipt}=input;
  const existing=await lookup(desk,ownerSecret,receipt,reserved.marker,transport);
  if (existing!==null) return existing;
  let observed;
  try { observed=await transport.create(reserved.payload); } catch { return unknown(); }
  const result=desk.recordDelivery(ownerSecret,receipt,observed);
  return result.ok ? result : mismatch();
}

export async function reconcileReviewedIssue(desk,secret,receipt,transport) {
  if (!isDurableFeedbackJournal(desk) || !transport || typeof transport.findExact!=='function') return unknown();
  const status=desk.deliveryStatus(secret,receipt);
  if (!status.ok || status.status==='confirmed') return status;
  const found=await lookup(desk,secret,receipt,status.marker,transport);
  return found ?? unknown();
}
