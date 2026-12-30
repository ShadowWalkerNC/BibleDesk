// Private rehearsal adapted from the verified intake. A process-local queue only.
// Optional QA storage lives outside this module. No saved report text or live issue.
import crypto from 'node:crypto';

export const PROJECT_ALLOWLIST = Object.freeze(['bibledesk']);
export const SOURCES = Object.freeze(['app', 'web', 'discord']);
export const SUMMARY_MAX = 500;
export const SUMMARY_MIN = 1;
export const DETAILS_MAX = 2000;
export const SOURCE_ID_MAX = 128;
export const LIMIT_PER_HOUR = 5;
export const WINDOW_MS = 3_600_000;
// Reject: payloads that look like credentials/secrets. These are refused,
// never stored, never echoed.
const REJECT_RE = new RegExp(
  [
    'password\\s*[:=]',
    'passwd\\s*[:=]',
    'api[_-]?key\\s*[:=]',
    '\\bsecret\\s*[:=]',
    'ghp_[A-Za-z0-9]{8,}',
    'gho_[A-Za-z0-9]{8,}',
    'sk-(live|test)-[A-Za-z0-9]+',
    'xox[bpas]-[A-Za-z0-9-]+',
    'bearer\\s+[A-Za-z0-9._~+/-]{8,}',
    'BEGIN [A-Z ]*PRIVATE KEY',
  ].join('|'),
  'i',
);
const EMAIL_RE = /[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}/g;
// Loose international-ish phone matcher; requires 7+ digits with separators
// so plain version numbers ("v26") and short counts never match.
const PHONE_RE = /\+?\d[\d .()-]{5,}\d/g;
// Whole URL redacted only when its query string names a secret-ish param.
const SECRET_URL_RE = /https?:\/\/[^\s"'<>]*[?&](token|secret|api[_-]?key|password|auth)[^=\s]*=[^\s"'<>]*/gi;

const sha256hex = (s) => crypto.createHash('sha256').update(s, 'utf8').digest('hex');

export function normalizeSummary(s) {
  return s.toLowerCase().trim().replace(/\s+/g, ' ');
}

// Stable per-envelope receipt: same (source, sourceMessageId) always yields
// the same receipt, on any machine (portable: pure sha256, no randomness).
export function receiptFor({ source, sourceMessageId }) {
  return `FBK-${sha256hex(`${source}\u0000${sourceMessageId}`).slice(0, 8).toUpperCase()}`;
}

// Cross-source fingerprint: same normalized content from a *different*
// source prompts manual review. Never merge on wording alone.
export function fingerprintFor({ project, summary }) {
  return sha256hex(`${project}\u0000${normalizeSummary(summary)}`);
}

function redactText(text) {
  let out = text;
  let redacted = false;
  out = out.replace(SECRET_URL_RE, () => {
    redacted = true;
    return '[redacted-url]';
  });
  out = out.replace(EMAIL_RE, () => {
    redacted = true;
    return '[redacted-email]';
  });
  out = out.replace(PHONE_RE, (m) => {
    const digits = m.replace(/\D/g, '');
    // 7+ digits with separators, but not a bare version/date fragment.
    if (digits.length >= 7 && /[ .()-]/.test(m)) {
      redacted = true;
      return '[redacted-phone]';
    }
    return m;
  });
  return { text: out, redacted };
}

function failClosed() {
  // Generic on purpose: missing, malformed, and wrong secrets are
  // indistinguishable to the caller.
  return { ok: false, error: 'not-authorized' };
}

export function createIntake({ ownerSecret, items = [] } = {}) {
  if (typeof ownerSecret !== 'string' || !ownerSecret.trim()) throw new Error('reviewer-required');

  function checkAuth(secret) {
    if (typeof secret !== 'string') return false;
    const a = crypto.createHash('sha256').update(secret, 'utf8').digest();
    const b = crypto.createHash('sha256').update(ownerSecret, 'utf8').digest();
    return crypto.timingSafeEqual(a, b);
  }

  function validate(envelope) {
    if (!envelope || typeof envelope !== 'object') return 'invalid-envelope';
    if (envelope.contactOptIn !== false || envelope.contact || envelope.senderRef) return 'unexpected-contact';
    const { source, sourceMessageId, project, summary, details, shareOptIn } = envelope;
    if (!SOURCES.includes(source)) return 'invalid-source';
    if (typeof sourceMessageId !== 'string' || sourceMessageId.length < 1 || sourceMessageId.length > SOURCE_ID_MAX) {
      return 'invalid-source-id';
    }
    if (!PROJECT_ALLOWLIST.includes(project)) return 'invalid-project';
    if (typeof summary !== 'string' || summary.length < SUMMARY_MIN || summary.length > SUMMARY_MAX) return 'invalid-summary';
    if (details !== undefined && (typeof details !== 'string' || details.length > DETAILS_MAX)) return 'invalid-details';
    if (typeof shareOptIn !== 'boolean') return 'invalid-consent';
    return null;
  }

  function submit(envelope) {
    const invalid = validate(envelope);
    if (invalid) {
      return { ok: false, error: invalid };
    }
    const { source, sourceMessageId, project, summary, details = '', shareOptIn } = envelope;
    if (REJECT_RE.test(summary) || (details && REJECT_RE.test(details))) {
      return { ok: false, error: 'sensitive-payload-rejected' };
    }
    const redactedSummary = redactText(summary);
    const redactedDetails = details ? redactText(details) : { text: '', redacted: false };
    // Adapter supplies a hashed transport ID and the digest of the reviewed copy.
    const sourceKey = sourceMessageId;
    const replay = items.find(i => i.sourceKey === sourceKey);
    if (replay) {
      if (replay.digest !== envelope.digest || replay.source !== source || replay.shareOptIn !== shareOptIn)
        return { ok: false, error: 'message-conflict' };
      // An exact repeat reattaches reviewer text in memory only.
      replay.summary = redactedSummary.text;
      replay.details = redactedDetails.text;
      return { ok: true, duplicate: true, receipt: replay.receipt, issueId: replay.issueId };
    }
    const receipt = receiptFor({ source, sourceMessageId });
    const t = Date.now();
    const hits = items.filter(i => i.source === source && Date.parse(i.created) > t - WINDOW_MS);
    if (hits.length >= LIMIT_PER_HOUR) return { ok: false, error: 'rate-limited' };
    const fingerprint = fingerprintFor({ project, summary: redactedSummary.text });
    const canonical = items.find((i) => i.fingerprint === fingerprint && !i.duplicateOf);
    // Similar wording is only a triage hint, not proof of identical submission.
    // Every distinct source ID keeps its own issue and consent unless an owner
    // later verifies a duplicate explicitly.
    const duplicateCandidate = canonical?.receipt ?? null;
    const duplicateOf = null;
    const status = 'pending';
    const issueId = 'BD-' + String(items.length + 1).padStart(4, '0');
    if (items.length >= 128) return { ok: false, error: 'queue-full' };
    if (items.some(i => i.receipt === receipt)) return { ok: false, error: 'ambiguous-receipt' };
    items.push({
      created: new Date(t).toISOString(),
      kind: 'feedback',
      project,
      summary: redactedSummary.text,
      receipt,
      source,
      sourceKey,
      digest: envelope.digest,
      prepared: null,
      fingerprint,
      details: redactedDetails.text,
      shareOptIn,
      redacted: redactedSummary.redacted || redactedDetails.redacted,
      issueId,
      duplicateCandidate,
      duplicateOf,
      status,
    });
    return { ok: true, duplicate: false, receipt };
  }

  function read(secret) {
    if (!checkAuth(secret)) {
      return failClosed();
    }
    // Reviewer view only. Never pass this object to an issue writer.
    return {
      ok: true,
      items: items.map((i) => ({
        receipt: i.receipt,
        issueId: i.issueId,
        source: i.source,
        project: i.project,
        summary: i.summary,
        details: i.details,
        status: i.status,
        prepared: !!i.prepared,
        needsCopy: !i.summary,
        duplicateCandidate: i.duplicateCandidate ?? null,
        duplicateOf: i.duplicateOf ?? null,
        shareOptIn: i.shareOptIn,
        created: i.created,
      })),
    };
  }

  function review(secret, receipt, decision) {
    if (!checkAuth(secret)) {
      return failClosed();
    }
    const allowed = ['confirmed', 'declined'];
    if (!allowed.includes(decision)) {
      return { ok: false, error: 'invalid-decision' };
    }
    const item = items.find((i) => i.receipt === receipt);
    if (!item) {
      return { ok: false, error: 'not-found' };
    }
    if (item.duplicateOf || item.duplicateCandidate) return { ok: false, error: 'duplicate-review-required' };
    if (!item.summary) return { ok: false, error: 'copy-required' };
    // An explicitly reserved external attempt may already be in flight.
    // Do not silently rewrite its consent decision as if cancellation worked.
    if (item.delivery && item.status !== decision) return {ok:false,error:'delivery-already-reserved'};
    item.status = decision;
    return { ok: true, receipt, issueId: item.issueId, status: decision };
  }

  function linkDuplicate(secret, receipt, canonicalReceipt) {
    if (!checkAuth(secret)) return failClosed();
    const item = items.find(i => i.receipt === receipt);
    const canonical = items.find(i => i.receipt === canonicalReceipt);
    if (!item || !canonical || item === canonical || item.project !== canonical.project || item.fingerprint !== canonical.fingerprint || canonical.duplicateOf || item.duplicateCandidate !== canonicalReceipt || item.status !== 'pending' || item.duplicateOf) return {ok:false,error:'not-verifiable'};
    if (!item.summary || !canonical.summary) return {ok:false,error:'copy-required'};
    item.duplicateOf = canonical.receipt;
    item.status = 'duplicate';
    item.issueId = canonical.issueId;
    return {ok:true,receipt,item: item.issueId};
  }
  return { submit, read, review, linkDuplicate };
}
