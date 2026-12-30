// Explicit opt-in for an isolated QA directory. No text, credentials or user IDs on disk.
import { createHmac, timingSafeEqual } from 'node:crypto';
import { lstatSync, mkdtempSync } from 'node:fs';
import { join } from 'node:path';
import { DatabaseSync } from 'node:sqlite';
import { offlineFeedback } from './feedback-adapter.mjs';

const unavailable = () => new Error('feedback-journal-unavailable');
const filename = 'review.sqlite';
const durableHandles = new WeakSet();
export const isDurableFeedbackJournal = desk => !!desk && durableHandles.has(desk);

function requireKey(key) {
  // Synthetic, externally retained QA key only. Never accept a login password here.
  if (typeof key !== 'string' || !/^[a-f0-9]{64}$/.test(key)) throw unavailable();
}

export function createFeedbackJournal(parent, key) {
  requireKey(key);
  return connect(mkdtempSync(join(parent,'feedback-qa-')), key, true);
}

export function reopenFeedbackJournal(directory, key) {
  requireKey(key);
  return connect(directory, key, false);
}

function connect(directory, key, create) {
  const path = join(directory, filename);
  const mac = data => createHmac('sha256', Buffer.from(key,'hex'))
    .update('BibleDesk/support/qa/v1\0').update(data).digest();
  let db;
  try {
    if (!lstatSync(directory).isDirectory()) throw unavailable();
    if (!create) {
      const file = lstatSync(path);
      if (!file.isFile() || file.nlink !== 1 || !file.size || file.size > 1024*1024) throw unavailable();
    }
    db = new DatabaseSync(path);
    db.exec('PRAGMA trusted_schema=OFF; PRAGMA synchronous=FULL; PRAGMA busy_timeout=0;');
    if (create) {
      db.exec('BEGIN IMMEDIATE; CREATE TABLE ledger (id INTEGER PRIMARY KEY CHECK(id=1), data TEXT NOT NULL, tag BLOB NOT NULL) STRICT;');
      db.prepare('INSERT INTO ledger VALUES (1,?,?)').run('[]',mac('[]'));
      db.exec('COMMIT');
    }
    const read = db.prepare('SELECT data, tag FROM ledger WHERE id=1');
    const save = db.prepare('UPDATE ledger SET data=?, tag=? WHERE id=1');
    function checked() {
      const row = read.get();
      if (!row || typeof row.data !== 'string' || row.data.length > 128*1024 ||
          !timingSafeEqual(mac(row.data),row.tag)) throw unavailable();
      return row.data;
    }
    let previous = checked();
    const items = JSON.parse(previous);
    if (!Array.isArray(items) || items.length > 128) throw unavailable();
    // Explicit projection. Only hashes, generated references, rate-limit time,
    // source enum, consent and decision state survive. Text must be shown again.
    const snapshot = () => JSON.stringify(items.map(i => ({
      source:i.source, sourceKey:i.sourceKey, digest:i.digest, fingerprint:i.fingerprint,
      created:i.created, receipt:i.receipt, issueId:i.issueId, shareOptIn:i.shareOptIn,
      status:i.status, duplicateCandidate:i.duplicateCandidate, duplicateOf:i.duplicateOf,
      prepared:i.prepared, delivery:i.delivery,
    })));
    if (snapshot() !== previous) throw unavailable();
    for (const item of items) item.project = 'bibledesk';
    const desk = offlineFeedback(key, items);
    let handle;
    const close = () => {
      if (handle) durableHandles.delete(handle);
      if (db) { db.close(); db = null; }
    };
    function guarded(action) {
      return (...args) => {
        try {
          // Reserve the writer before checking freshness. Never return a draft
          // or acknowledge a mutation before the corresponding commit.
          db.exec('BEGIN IMMEDIATE');
          if (checked() !== previous) throw unavailable();
          const result = action(...args);
          const next = snapshot();
          if (next !== previous) {
            if (!result.ok || next.length > 128*1024 || save.run(next, mac(next)).changes !== 1 ||
                checked() !== next)
              throw unavailable();
          }
          db.exec('COMMIT');
          previous = next;
          return result;
        } catch {
          // The in-memory operation may already have run. Discard the whole handle.
          try { db.exec('ROLLBACK'); } catch {}
          close();
          return {ok:false,error:'feedback-journal-unavailable'};
        }
      };
    }
    handle = { directory, close, receive:guarded(desk.receive), receiveDiscord:guarded(desk.receiveDiscord), read:guarded(desk.read),
      review:guarded(desk.review), resolveDuplicate:guarded(desk.resolveDuplicate),
      prepareIssue:guarded(desk.prepareIssue), reserveDelivery:guarded(desk.reserveDelivery),
      deliveryStatus:guarded(desk.deliveryStatus), recordDelivery:guarded(desk.recordDelivery) };
    durableHandles.add(handle);
    return handle;
  } catch {
    db?.close();
    throw unavailable();
  }
}
