import test, { before, after } from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { NextRequest } from 'next/server';
import {
  formatGeminiErrorMessage,
  GEMINI_MODELS,
  isUpstreamApiKeyError,
  isValidByokGeminiKey,
  isValidByokMuseKey,
} from '../src/lib/gemini';
import { checkRateLimit, hashBucket } from '../src/lib/rate-limit';
import { getDb } from '../src/db';
import { normalizeSearchQuery } from '../src/app/api/search/route';
import { POST as commentaryPost } from '../src/app/api/commentary/route';
import { POST as askPost } from '../src/app/api/ask/route';
import { POST as validatePost } from '../src/app/api/byok/validate/route';
import { POST as researchPost } from '../src/app/api/research/route';
import { POST as notesPost } from '../src/app/api/notes/route';
import { POST as collectionsPost } from '../src/app/api/collections/route';

let prevPgliteDir: string | undefined;
let prevDatabaseUrl: string | undefined;
let tempPgliteDir: string;

before(() => {
  prevPgliteDir = process.env.PGLITE_DATA_DIR;
  prevDatabaseUrl = process.env.DATABASE_URL;
  tempPgliteDir = fs.mkdtempSync(path.join(os.tmpdir(), 'bibledesk-ratelimit-'));
  delete process.env.DATABASE_URL;
  process.env.PGLITE_DATA_DIR = tempPgliteDir;
});

after(async () => {
  try {
    if (tempPgliteDir && fs.existsSync(tempPgliteDir) && fs.readdirSync(tempPgliteDir).length > 0) {
      const db = await getDb().catch(() => null);
      const client = (db as { $client?: { close?: () => Promise<void> } } | null)?.$client;
      if (client && typeof client.close === 'function') {
        await client.close();
      }
    }
  } finally {
    if (prevPgliteDir === undefined) delete process.env.PGLITE_DATA_DIR;
    else process.env.PGLITE_DATA_DIR = prevPgliteDir;

    if (prevDatabaseUrl === undefined) delete process.env.DATABASE_URL;
    else process.env.DATABASE_URL = prevDatabaseUrl;

    if (tempPgliteDir) {
      fs.rmSync(tempPgliteDir, { recursive: true, force: true });
    }
  }
});

test('GEMINI_MODELS prioritizes verified GA Flash models', () => {
  assert.ok(GEMINI_MODELS.includes('gemini-2.5-flash'));
  assert.ok(GEMINI_MODELS.includes('gemini-2.0-flash'));
  assert.ok(!GEMINI_MODELS.includes('gemini-3.8-flash'));
});

test('BYOK key validators reject arbitrary bypass strings', () => {
  assert.equal(isValidByokGeminiKey('bypass'), false);
  assert.equal(isValidByokGeminiKey('INVALID-KEY-12345'), false);
  assert.equal(isValidByokGeminiKey('AIzaSyValidFormatKey1234567890abcdef'), true);

  assert.equal(isValidByokMuseKey('bypass'), false);
  assert.equal(isValidByokMuseKey('muse_1234567890abcdef'), true);
  assert.equal(isValidByokMuseKey('AIzaSyValidFormatKey1234567890abcdef'), true);
});

test('formatGeminiErrorMessage never echoes raw upstream JSON blobs', () => {
  const err = Object.assign(
    new Error('{"error":{"code":400,"message":"API key not valid.","status":"INVALID_ARGUMENT"}}'),
    { status: 400 }
  );
  assert.equal(isUpstreamApiKeyError(err), true);
  const formatted = formatGeminiErrorMessage(err);
  assert.ok(!formatted.includes('{'));
  assert.match(formatted, /Invalid Gemini API key/i);
});

test('hashBucket does not use static "bibledesk" salt when IP_HASH_SALT is unset', () => {
  const prev = process.env.IP_HASH_SALT;
  delete process.env.IP_HASH_SALT;
  try {
    const a = hashBucket('ask', '127.0.0.1');
    const b = hashBucket('ask', '127.0.0.1');
    assert.equal(a, b);
    // Recomputing with legacy static salt 'bibledesk' must not match
    const legacy = createHash('sha256').update('ask:127.0.0.1:bibledesk').digest('hex');
    assert.notEqual(a, legacy);
  } finally {
    if (prev === undefined) delete process.env.IP_HASH_SALT;
    else process.env.IP_HASH_SALT = prev;
  }
});

test('normalizeSearchQuery unwraps quotes and normalizes Psalm -> Psalms', () => {
  assert.equal(normalizeSearchQuery('"for God so loved"'), 'for God so loved');
  assert.equal(normalizeSearchQuery("'for God so loved'"), 'for God so loved');
  assert.equal(normalizeSearchQuery('Psalm 23:1'), 'Psalms 23:1');
  assert.equal(normalizeSearchQuery('John 3:16'), 'John 3:16');
});

test('POST /api/commentary returns JSON 405 with Allow: GET', async () => {
  const res = await commentaryPost();
  assert.equal(res.status, 405);
  assert.equal(res.headers.get('Allow'), 'GET');
  const body = await res.json();
  assert.match(body.error, /Method not allowed/i);
});

test('POST /api/ask rejects arbitrary x-muse-api-key and invalid x-gemini-api-key with 401', async () => {
  const reqMuse = new NextRequest('http://localhost:3000/api/ask', {
    method: 'POST',
    headers: {
      'content-type': 'application/json',
      'x-muse-api-key': 'bypass',
    },
    body: JSON.stringify({ question: 'What does John 3:16 mean?' }),
  });
  const resMuse = await askPost(reqMuse);
  assert.equal(resMuse.status, 401);
  const bodyMuse = await resMuse.json();
  assert.equal(bodyMuse.code, 'INVALID_API_KEY');

  const reqGem = new NextRequest('http://localhost:3000/api/ask', {
    method: 'POST',
    headers: {
      'content-type': 'application/json',
      'x-gemini-api-key': 'INVALID-KEY-12345',
    },
    body: JSON.stringify({ question: 'What does John 3:16 mean?' }),
  });
  const resGem = await askPost(reqGem);
  assert.equal(resGem.status, 401);
  const bodyGem = await resGem.json();
  assert.equal(bodyGem.code, 'INVALID_API_KEY');
});

test('POST /api/byok/validate accepts { key } alias and rejects invalid format cleanly', async () => {
  const req = new NextRequest('http://localhost:3000/api/byok/validate', {
    method: 'POST',
    headers: { 'content-type': 'application/json', 'x-real-ip': '10.0.0.99' },
    body: JSON.stringify({ key: 'INVALID-KEY-12345' }),
  });
  const res = await validatePost(req);
  assert.equal(res.status, 400);
  const body = await res.json();
  assert.equal(body.valid, false);
  assert.match(body.error, /AIza/i);
});

test('checkRateLimit enforces concurrent burst atomicity (10 concurrent calls, limit 5)', async () => {
  const identity = `burst-${Date.now()}-${Math.random().toString(36).slice(2, 8)}`;
  const results = await Promise.all(
    Array.from({ length: 10 }, () =>
      checkRateLimit(identity, {
        namespace: 'test-burst',
        limit: 5,
        windowMs: 60_000,
      })
    )
  );

  const allowed = results.filter((r) => r.allowed);
  const denied = results.filter((r) => !r.allowed);

  assert.equal(allowed.length, 5, 'Expected exactly 5 allowed calls in concurrent burst');
  assert.equal(denied.length, 5, 'Expected exactly 5 denied calls in concurrent burst');
  for (const d of denied) {
    assert.equal(d.remaining, 0);
  }
});

test('checkRateLimit resets quota after window expiry', async () => {
  const identity = `expiry-${Date.now()}-${Math.random().toString(36).slice(2, 8)}`;
  const opts = { namespace: 'test-expiry', limit: 2, windowMs: 600 };

  const r1 = await checkRateLimit(identity, opts);
  assert.equal(r1.allowed, true);
  assert.equal(r1.remaining, 1);

  const r2 = await checkRateLimit(identity, opts);
  assert.equal(r2.allowed, true);
  assert.equal(r2.remaining, 0);

  const r3 = await checkRateLimit(identity, opts);
  assert.equal(r3.allowed, false);
  assert.equal(r3.remaining, 0);

  await new Promise((resolve) => setTimeout(resolve, 700));

  const r4 = await checkRateLimit(identity, opts);
  assert.equal(r4.allowed, true);
  assert.equal(r4.remaining, 1);
});

test('checkRateLimit fails closed without throwing when backing store is unreachable', () => {
  const tsxCli = path.join(process.cwd(), 'node_modules', 'tsx', 'dist', 'cli.mjs');
  const invalidPgliteFile = path.join(
    os.tmpdir(),
    `bibledesk-invalid-pglite-${Date.now()}-${Math.random().toString(36).slice(2, 8)}.tmp`
  );
  fs.writeFileSync(invalidPgliteFile, 'not-a-directory', 'utf8');

  const script = [
    '(async () => {',
    "  const { checkRateLimit } = await import('./src/lib/rate-limit');",
    "  const res = await checkRateLimit('fail-closed-identity', { namespace: 'test-fail-closed', limit: 5, windowMs: 60000 });",
    '  process.stdout.write(JSON.stringify({ allowed: res.allowed, remaining: res.remaining }) + "\\n");',
    '  process.exit(0);',
    '})().catch((err) => {',
    '  console.error(err);',
    '  process.exit(1);',
    '});',
  ].join('\n');

  const childEnv: NodeJS.ProcessEnv = {
    ...process.env,
    PGLITE_DATA_DIR: invalidPgliteFile,
  };
  delete childEnv.DATABASE_URL;

  try {
    const stdout = execFileSync(process.execPath, [tsxCli, '-e', script], {
      cwd: process.cwd(),
      env: childEnv,
      encoding: 'utf8',
      timeout: 120_000,
    });

    const lastLine = stdout.trim().split(/\r?\n/).pop() || '';
    const parsed = JSON.parse(lastLine);
    assert.deepEqual(parsed, { allowed: false, remaining: 0 });
  } finally {
    fs.rmSync(invalidPgliteFile, { force: true });
  }
});

test('POST /api/research rejects invalid x-gemini-api-key and x-muse-api-key with 401 INVALID_API_KEY', async () => {
  const reqGem = new NextRequest('http://localhost:3000/api/research', {
    method: 'POST',
    headers: {
      'content-type': 'application/json',
      'x-gemini-api-key': 'INVALID-KEY-12345',
    },
    body: JSON.stringify({ query: 'What does John 3:16 mean?' }),
  });
  const resGem = await researchPost(reqGem);
  assert.equal(resGem.status, 401);
  const bodyGem = await resGem.json();
  assert.equal(bodyGem.code, 'INVALID_API_KEY');

  const reqMuse = new NextRequest('http://localhost:3000/api/research', {
    method: 'POST',
    headers: {
      'content-type': 'application/json',
      'x-muse-api-key': 'bypass',
    },
    body: JSON.stringify({ query: 'What does John 3:16 mean?' }),
  });
  const resMuse = await researchPost(reqMuse);
  assert.equal(resMuse.status, 401);
  const bodyMuse = await resMuse.json();
  assert.equal(bodyMuse.code, 'INVALID_API_KEY');
});

test('POST /api/research rejects unsupported muse_ prefix x-muse-api-key with 401 INVALID_API_KEY', async () => {
  const reqMuse = new NextRequest('http://localhost:3000/api/research', {
    method: 'POST',
    headers: {
      'content-type': 'application/json',
      'x-muse-api-key': 'muse_invalid_test_key_12345',
    },
    body: JSON.stringify({ query: 'What does John 3:16 mean?' }),
  });
  const resMuse = await researchPost(reqMuse);
  assert.equal(resMuse.status, 401);
  const bodyMuse = await resMuse.json();
  assert.equal(bodyMuse.code, 'INVALID_API_KEY');
});

test('POST /api/notes, /api/collections, and /api/research return 400 on malformed JSON', async () => {
  const makeBadReq = (url: string) =>
    new NextRequest(url, {
      method: 'POST',
      headers: { 'content-type': 'application/json' },
      body: '{"broken":',
    });

  const notesRes = await notesPost(makeBadReq('http://localhost:3000/api/notes'));
  assert.equal(notesRes.status, 400);
  const notesBody = await notesRes.json();
  assert.match(notesBody.error, /Invalid JSON/i);

  const collRes = await collectionsPost(makeBadReq('http://localhost:3000/api/collections'));
  assert.equal(collRes.status, 400);
  const collBody = await collRes.json();
  assert.match(collBody.error, /Invalid JSON/i);

  const researchRes = await researchPost(makeBadReq('http://localhost:3000/api/research'));
  assert.equal(researchRes.status, 400);
  const researchBody = await researchRes.json();
  assert.match(researchBody.error, /Invalid JSON/i);
});
