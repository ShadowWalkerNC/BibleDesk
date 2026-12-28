import test, { before, after } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { NextRequest } from 'next/server';
import { getDb } from '../src/db/index';
import { GET as chapterGet } from '../src/app/api/bible/chapter/route';
import { normalizeBookAlias } from '../src/lib/books';
import { GET as bibleSearchGet } from '../src/app/api/bible/search/route';
import { POST as directSearch } from '../src/app/api/search/direct/route';
import { TRANSLATIONS } from '../src/types';
import { fetchPassage } from '../src/lib/bible';
import { getLocalChapter, searchLocalBible } from '../src/lib/bible-local';
import { GET as repairGet } from '../src/app/api/system/repair/route';
import { GET as graphGet } from '../src/app/api/graph/route';
import { POST as mcpPost } from '../src/app/api/mcp/route';

let tmpDir: string;
let prevPgliteDir: string | undefined;
let prevDbUrl: string | undefined;

before(() => {
  prevPgliteDir = process.env.PGLITE_DATA_DIR;
  prevDbUrl = process.env.DATABASE_URL;
  tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), 'bibledesk-test-mod-'));
  process.env.PGLITE_DATA_DIR = tmpDir;
  delete process.env.DATABASE_URL;
});

after(async () => {
  try {
    delete process.env.DATABASE_URL;
    const db = (await getDb()) as { $client?: { close?: () => Promise<void> } };
    await db.$client?.close?.();
  } catch {
    // Ignore close errors during test teardown
  } finally {
    if (prevPgliteDir === undefined) delete process.env.PGLITE_DATA_DIR;
    else process.env.PGLITE_DATA_DIR = prevPgliteDir;

    if (prevDbUrl === undefined) delete process.env.DATABASE_URL;
    else process.env.DATABASE_URL = prevDbUrl;

    if (tmpDir) {
      fs.rmSync(tmpDir, { recursive: true, force: true });
    }
  }
});

test('normalizeBookAlias maps Psalm -> Psalms', () => {
  assert.equal(normalizeBookAlias('Psalm'), 'Psalms');
  assert.equal(normalizeBookAlias('psalm'), 'Psalms');
  assert.equal(normalizeBookAlias('John'), 'John');
});

test('held KJV is absent from public choices and rejected before retrieving any text', async () => {
  assert.deepEqual(TRANSLATIONS.map(t => t.id), ['web', 'asv', 'darby', 'bbe', 'ylt']);
  assert.equal(getLocalChapter('John', 3, 'kjv'), null);
  assert.deepEqual(searchLocalBible('love', 'kjv'), { results: [], total: 0 });
  assert.equal((await fetchPassage('John 3:16', 'kjv')).error, 'Unsupported translation');
  const chapter = await chapterGet(new NextRequest('http://localhost/api/bible/chapter?book=John&chapter=3&translation=KJV'));
  const search = await bibleSearchGet(new NextRequest('http://localhost/api/bible/search?q=love&translation=kjv'));
  const direct = await directSearch(new NextRequest('http://localhost/api/search/direct', {
    method: 'POST', body: JSON.stringify({ query: 'John 3:16', translation: 'kjv' }),
  }));
  for (const response of [chapter, search, direct]) {
    assert.equal(response.status, 400);
    assert.match((await response.json()).error, /translation/i);
  }
});

test('GET /api/bible/chapter accepts uppercase translation ASV and Psalm alias and includes book_name/chapter', async () => {
  const req = new NextRequest('http://localhost:3000/api/bible/chapter?book=Psalm&chapter=23&translation=ASV');
  const res = await chapterGet(req);
  assert.equal(res.status, 200);
  const body = await res.json();
  assert.equal(body.success, true);
  assert.equal(body.passage.translation_id, 'asv');
  assert.ok(body.passage.verses.length >= 6);
  for (const v of body.passage.verses) {
    assert.equal(v.book_name, 'Psalms');
    assert.equal(v.chapter, 23);
    assert.equal(typeof v.verse, 'number');
  }
});

test('GET /api/bible/search supports ?q= alias and gives accurate error when missing', async () => {
  const okReq = new NextRequest('http://localhost:3000/api/bible/search?q=shepherd&translation=WEB');
  const okRes = await bibleSearchGet(okReq);
  assert.equal(okRes.status, 200);
  const okBody = await okRes.json();
  assert.equal(okBody.success, true);
  assert.ok(okBody.results.length > 0);

  const missingReq = new NextRequest('http://localhost:3000/api/bible/search?term=grace');
  const missingRes = await bibleSearchGet(missingReq);
  assert.equal(missingRes.status, 400);
  const missingBody = await missingRes.json();
  assert.match(missingBody.error, /Missing required search parameter/i);
});

test('GET /api/system/repair?action=test_ai&key=... is rejected with 405', async () => {
  const res = await repairGet();
  assert.equal(res.status, 405);
  assert.equal(res.headers.get('Allow'), 'POST');
});

test('GET /api/graph?ref= scopes response metadata to ref', async () => {
  const req = new NextRequest('http://localhost:3000/api/graph?ref=John%203:16');
  const res = await graphGet(req);
  assert.equal(res.status, 200);
  const body = await res.json();
  assert.equal(body.meta.subgraph, true);
  assert.equal(body.meta.ref, 'John 3:16');
});

test('GET /api/graph?ref= returns consistent 200 empty scoped subgraph for unknown refs in both local and DATABASE_URL modes', async () => {
  const origDatabaseUrl = process.env.DATABASE_URL;
  try {
    delete process.env.DATABASE_URL;
    const localReq = new NextRequest('http://localhost:3000/api/graph?ref=Nonexistent%2099:99');
    const localRes = await graphGet(localReq);
    assert.equal(localRes.status, 200);
    const localBody = await localRes.json();
    assert.equal(localBody.success, true);
    assert.deepEqual(localBody.nodes, []);
    assert.deepEqual(localBody.edges, []);
    assert.deepEqual(localBody.meta, {
      nodeCount: 0,
      edgeCount: 0,
      subgraph: true,
      ref: 'Nonexistent 99:99',
    });

    process.env.DATABASE_URL = 'postgresql://127.0.0.1:5432/bibledesk';
    const dbReq = new NextRequest('http://localhost:3000/api/graph?ref=Nonexistent%2099:99');
    const dbRes = await graphGet(dbReq);
    assert.equal(dbRes.status, 200);
    const dbBody = await dbRes.json();
    assert.equal(dbBody.success, true);
    assert.deepEqual(dbBody.nodes, []);
    assert.deepEqual(dbBody.edges, []);
    assert.deepEqual(dbBody.meta, {
      nodeCount: 0,
      edgeCount: 0,
      subgraph: true,
      ref: 'Nonexistent 99:99',
    });

    // Explicit missing nodeKey still returns 404 even when ref is also provided
    const explicitMissingReq = new NextRequest(
      'http://localhost:3000/api/graph?nodeKey=nonexistent-node-xyz&ref=John%203:16'
    );
    const explicitMissingRes = await graphGet(explicitMissingReq);
    assert.equal(explicitMissingRes.status, 404);
    const explicitMissingBody = await explicitMissingRes.json();
    assert.equal(explicitMissingBody.code, 'NOT_FOUND');
  } finally {
    if (origDatabaseUrl === undefined) {
      delete process.env.DATABASE_URL;
    } else {
      process.env.DATABASE_URL = origDatabaseUrl;
    }
  }
});

test('POST /api/mcp sanitizes unhandled internal errors and never leaks raw error strings', async () => {
  const origSecret = process.env.MCP_SECRET;
  const origGeminiKey = process.env.GEMINI_API_KEY;
  const origFetch = globalThis.fetch;

  process.env.MCP_SECRET = 'test-mcp-secret-regression';
  delete process.env.GEMINI_API_KEY;
  globalThis.fetch = async () => {
    throw new Error('SENSITIVE_INTERNAL_DB_ERROR: relation "secret_table" does not exist');
  };

  try {
    const req = new NextRequest('http://localhost:3000/api/mcp', {
      method: 'POST',
      headers: {
        'content-type': 'application/json',
        authorization: 'Bearer test-mcp-secret-regression',
      },
      body: JSON.stringify({
        jsonrpc: '2.0',
        id: 42,
        method: 'tools/call',
        params: {
          name: 'ask_bible_question',
          arguments: { question: 'What does Scripture teach about grace?' },
        },
      }),
    });

    const res = await mcpPost(req);
    assert.equal(res.status, 200);
    const body = await res.json();
    assert.equal(body.id, 42);
    assert.equal(body.error?.code, -32603);
    assert.equal(body.error?.message, 'Internal server error');
    const serialized = JSON.stringify(body);
    assert.equal(serialized.includes('SENSITIVE_INTERNAL_DB_ERROR'), false);
    assert.equal(serialized.includes('Gemini API key is required'), false);

    // Also verify upstream API key error is mapped cleanly without raw JSON blob leakage
    process.env.GEMINI_API_KEY = 'AIzaSyFakeKeyForRegressionTest0000000';
    globalThis.fetch = async () => {
      throw Object.assign(
        new Error('{"error":{"code":400,"message":"API_KEY_INVALID_RAW_BLOB","status":"INVALID_ARGUMENT"}}'),
        { status: 400 }
      );
    };

    const apiKeyReq = new NextRequest('http://localhost:3000/api/mcp', {
      method: 'POST',
      headers: {
        'content-type': 'application/json',
        authorization: 'Bearer test-mcp-secret-regression',
      },
      body: JSON.stringify({
        jsonrpc: '2.0',
        id: 43,
        method: 'tools/call',
        params: {
          name: 'ask_bible_question',
          arguments: { question: 'What does Scripture teach about peace?' },
        },
      }),
    });

    const apiKeyRes = await mcpPost(apiKeyReq);
    assert.equal(apiKeyRes.status, 200);
    const apiKeyBody = await apiKeyRes.json();
    assert.equal(apiKeyBody.id, 43);
    assert.equal(apiKeyBody.error?.code, -32603);
    assert.equal(
      apiKeyBody.error?.message,
      'Invalid Gemini API key. Check that the key is active in Google AI Studio.'
    );
    assert.equal(JSON.stringify(apiKeyBody).includes('API_KEY_INVALID_RAW_BLOB'), false);
  } finally {
    globalThis.fetch = origFetch;
    if (origSecret === undefined) delete process.env.MCP_SECRET;
    else process.env.MCP_SECRET = origSecret;
    if (origGeminiKey === undefined) delete process.env.GEMINI_API_KEY;
    else process.env.GEMINI_API_KEY = origGeminiKey;
  }
});
