import { test, describe, before, after } from 'node:test';
import assert from 'node:assert';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { NextRequest } from 'next/server';
import { GET as getChapter } from '../src/app/api/bible/chapter/route';
import { GET as getCrossReferences } from '../src/app/api/cross-references/route';
import { GET as getCommentary } from '../src/app/api/commentary/route';
import { POST as postResearch } from '../src/app/api/research/route';
import { GET as getNotes, POST as postNote, DELETE as deleteNote } from '../src/app/api/notes/route';
import { GET as getCollections, POST as postCollection } from '../src/app/api/collections/route';
import { GET as getSearch } from '../src/app/api/search/route';
import { POST as postValidateByok } from '../src/app/api/byok/validate/route';
import { seedDatabase } from '../src/db/seed';
import { signAuthToken } from '../src/lib/auth';
import { encryptByokKey, decryptByokKey } from '../src/lib/byok-crypto';
import { getDb, profiles, canonicalAnswers, users } from '../src/db';
import { eq } from 'drizzle-orm';

describe('BibleDesk Core Backend API Routes', () => {
  let tmpDir: string;
  let prevPgliteDir: string | undefined;
  let prevDbUrl: string | undefined;

  before(async () => {
    prevPgliteDir = process.env.PGLITE_DATA_DIR;
    prevDbUrl = process.env.DATABASE_URL;
    tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), 'bibledesk-test-api-'));
    process.env.PGLITE_DATA_DIR = tmpDir;
    delete process.env.DATABASE_URL;

    await seedDatabase();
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

  test('GET /api/bible/chapter returns scripture from database', async () => {
    const req = new NextRequest('http://localhost:3000/api/bible/chapter?book=John&chapter=1&translation=web');
    const res = await getChapter(req);
    assert.strictEqual(res.status, 200);

    const body = await res.json();
    assert.strictEqual(body.success, true);
    assert.strictEqual(body.source, 'database');
    assert.ok(body.passage.verses.length > 0);
    assert.strictEqual(body.passage.verses[0].verse, 1);
    assert.ok(body.passage.verses[0].text.includes('In the beginning was the Word'));
  });

  test('GET /api/cross-references surfaces related verses with text from DB', async () => {
    const req = new NextRequest('http://localhost:3000/api/cross-references?book=Genesis&chapter=1&verse=1');
    const res = await getCrossReferences(req);
    assert.strictEqual(res.status, 200);

    const body = await res.json();
    assert.strictEqual(body.success, true);
    assert.ok(body.crossReferences.length > 0);
    assert.ok(body.crossReferences[0].reference);
  });

  test('GET /api/commentary returns structured 5D evidence and confidence explanation', async () => {
    const req = new NextRequest('http://localhost:3000/api/commentary?verseRef=John 1:1');
    const res = await getCommentary(req);
    assert.strictEqual(res.status, 200);

    const body = await res.json();
    assert.strictEqual(body.success, true);
    const comm = body.commentary;
    assert.strictEqual(comm.verseRef, 'John 1:1');
    assert.strictEqual(comm.confidence, 'high');
    assert.ok(comm.dimensions.scripture);
    assert.ok(comm.dimensions.historical);
    assert.ok(comm.dimensions.original_language);
    assert.ok(comm.dimensions.theological);
    assert.ok(comm.dimensions.practical);
    assert.ok(comm.confidenceDerivation.rationale);
    assert.ok(comm.confidenceDerivation.factorScores);
  });

  test('POST /api/research processes research query, evaluates confidence, and cites real sources', async () => {
    const req = new NextRequest('http://localhost:3000/api/research', {
      method: 'POST',
      body: JSON.stringify({
        query: 'What is the historical background and meaning of Logos in John 1:1?',
        verseRef: 'John 1:1',
        userId: 'user_demo_01',
      }),
      headers: { 'Content-Type': 'application/json' },
    });

    const res = await postResearch(req);
    assert.strictEqual(res.status, 200);

    const body = await res.json();
    assert.strictEqual(body.success, true);
    const { finding } = body;
    assert.ok(finding.id);
    assert.strictEqual(finding.verseRef, 'John 1:1');
    assert.ok(finding.sources.length >= 2, 'Expected real sources');
    assert.ok(finding.sources[0].url.startsWith('https://'), 'Sources must be real URLs');
    assert.ok(finding.confidenceDerivation.rationale);
  });

  test('CRUD /api/notes persists and deletes notes per user', async () => {
    const testId = 'test_note_' + Date.now();
    // 1. Create note
    const postReq = new NextRequest('http://localhost:3000/api/notes', {
      method: 'POST',
      body: JSON.stringify({
        id: testId,
        userId: 'user_demo_01',
        verseRef: 'John 3:16',
        title: 'Unconditional Love',
        content: 'God gave His unique Son (monogenes) so all who believe have life.',
        tags: ['gospel', 'grace'],
      }),
      headers: { 'Content-Type': 'application/json' },
    });
    const postRes = await postNote(postReq);
    assert.strictEqual(postRes.status, 200);

    // 2. Fetch notes
    const getReq = new NextRequest('http://localhost:3000/api/notes?userId=user_demo_01');
    const getRes = await getNotes(getReq);
    assert.strictEqual(getRes.status, 200);
    const getBody = await getRes.json();
    const created = getBody.notes.find((n: any) => n.id === testId);
    assert.ok(created);
    assert.strictEqual(created.title, 'Unconditional Love');

    // 3. Delete note
    const delReq = new NextRequest(`http://localhost:3000/api/notes?id=${testId}`, { method: 'DELETE' });
    const delRes = await deleteNote(delReq);
    assert.strictEqual(delRes.status, 200);
  });

  test('POST and GET /api/collections organizes study collections and items', async () => {
    const collId = 'test_coll_' + Date.now();
    const createReq = new NextRequest('http://localhost:3000/api/collections', {
      method: 'POST',
      body: JSON.stringify({
        id: collId,
        userId: 'user_demo_01',
        name: 'Gospel of Grace Collection',
        description: 'Key passages on sovereign grace and salvation.',
        color: '#059669',
      }),
      headers: { 'Content-Type': 'application/json' },
    });
    const createRes = await postCollection(createReq);
    assert.strictEqual(createRes.status, 200);

    // Add item to collection
    const addItemReq = new NextRequest('http://localhost:3000/api/collections', {
      method: 'POST',
      body: JSON.stringify({
        action: 'add_item',
        collectionId: collId,
        itemType: 'verse',
        itemRef: 'John 3:16',
        notes: 'Golden verse of the New Testament',
      }),
      headers: { 'Content-Type': 'application/json' },
    });
    const addItemRes = await postCollection(addItemReq);
    assert.strictEqual(addItemRes.status, 200);

    // Retrieve collection with items
    const getReq = new NextRequest(`http://localhost:3000/api/collections?id=${collId}`);
    const getRes = await getCollections(getReq);
    assert.strictEqual(getRes.status, 200);
    const getBody = await getRes.json();
    assert.strictEqual(getBody.collection.name, 'Gospel of Grace Collection');
    assert.strictEqual(getBody.items.length, 1);
    assert.strictEqual(getBody.items[0].itemRef, 'John 3:16');
  });

  test('GET /api/search performs search across scripture, commentary, and notes', async () => {
    const req = new NextRequest('http://localhost:3000/api/search?q=beginning&scope=all');
    const res = await getSearch(req);
    assert.strictEqual(res.status, 200);

    const body = await res.json();
    assert.strictEqual(body.success, true);
    assert.ok(body.results.totalCount > 0);
    assert.ok(body.results.scripture.length > 0, 'Expected scripture matches for "beginning"');
    assert.ok(body.results.scripture.some((v: any) => v.book === 'John' || v.book === 'Genesis'));
  });

  test('Enforces strict cross-user ownership denial on notes, collections, and search', async () => {
    process.env.JWT_SECRET = process.env.JWT_SECRET || 'test-jwt-secret-for-bibledesk-suite';
    const aliceToken = await signAuthToken({ id: 'user_alice', email: 'alice@example.com', name: 'Alice' });
    const bobToken = await signAuthToken({ id: 'user_bob', email: 'bob@example.com', name: 'Bob' });

    const nonce = `${Date.now()}_${Math.random().toString(36).slice(2, 7)}`;
    const noteId = `alice_private_note_${nonce}`;
    const aliceSecret = `Secret_${nonce}`;

    // 1. Alice creates a private note
    const createNoteRes = await postNote(
      new NextRequest('http://localhost:3000/api/notes', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json', Authorization: `Bearer ${aliceToken}` },
        body: JSON.stringify({
          id: noteId,
          verseRef: 'Romans 8:28',
          title: 'Alice Private Reflection',
          content: aliceSecret,
        }),
      })
    );
    assert.strictEqual(createNoteRes.status, 200);

    // 2. Bob cannot read Alice's notes by passing ?userId=user_alice
    const bobReadRes = await getNotes(
      new NextRequest('http://localhost:3000/api/notes?userId=user_alice', {
        headers: { Authorization: `Bearer ${bobToken}` },
      })
    );
    assert.strictEqual(bobReadRes.status, 403);

    // 3. Bob cannot overwrite Alice's note by ID
    const bobOverwriteRes = await postNote(
      new NextRequest('http://localhost:3000/api/notes', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json', Authorization: `Bearer ${bobToken}` },
        body: JSON.stringify({
          id: noteId,
          verseRef: 'Romans 8:28',
          title: 'Forged by Bob',
          content: 'Hijacked',
        }),
      })
    );
    assert.strictEqual(bobOverwriteRes.status, 403);

    // 4. Bob cannot delete Alice's note by ID
    const bobDeleteRes = await deleteNote(
      new NextRequest(`http://localhost:3000/api/notes?id=${noteId}`, {
        method: 'DELETE',
        headers: { Authorization: `Bearer ${bobToken}` },
      })
    );
    assert.strictEqual(bobDeleteRes.status, 403);

    // 5. Bob's search does not leak Alice's private note
    const bobSearchRes = await getSearch(
      new NextRequest(`http://localhost:3000/api/search?q=${aliceSecret}&scope=notes`, {
        headers: { Authorization: `Bearer ${bobToken}` },
      })
    );
    const bobSearchBody = await bobSearchRes.json();
    assert.strictEqual(bobSearchBody.results.notes.length, 0, 'Search must not leak another user\'s notes');

    // 6. Alice's search DOES find her own note
    const aliceSearchRes = await getSearch(
      new NextRequest(`http://localhost:3000/api/search?q=${aliceSecret}&scope=notes`, {
        headers: { Authorization: `Bearer ${aliceToken}` },
      })
    );
    const aliceSearchBody = await aliceSearchRes.json();
    assert.strictEqual(aliceSearchBody.results.notes.length, 1);

    // Clean up Alice's note
    await deleteNote(
      new NextRequest(`http://localhost:3000/api/notes?id=${noteId}`, {
        method: 'DELETE',
        headers: { Authorization: `Bearer ${aliceToken}` },
      })
    );

    // 7. Alice creates a collection; Bob cannot read it or add items to it
    const collId = 'alice_coll_' + Date.now();
    await postCollection(
      new NextRequest('http://localhost:3000/api/collections', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json', Authorization: `Bearer ${aliceToken}` },
        body: JSON.stringify({ id: collId, name: 'Alice Private Collection' }),
      })
    );

    const bobGetCollRes = await getCollections(
      new NextRequest(`http://localhost:3000/api/collections?id=${collId}`, {
        headers: { Authorization: `Bearer ${bobToken}` },
      })
    );
    assert.strictEqual(bobGetCollRes.status, 403);

    const bobAddItemRes = await postCollection(
      new NextRequest('http://localhost:3000/api/collections', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json', Authorization: `Bearer ${bobToken}` },
        body: JSON.stringify({
          action: 'add_item',
          collectionId: collId,
          itemType: 'verse',
          itemRef: 'John 1:1',
        }),
      })
    );
    assert.strictEqual(bobAddItemRes.status, 403);
  });

  test('Drizzle migration schema includes profiles.byok_muse_key and canonical_answers.embedding', async () => {
    const db = await getDb();
    await db
      .insert(users)
      .values({ id: 'user_schema_check', email: 'schema@bibledesk.local', name: 'Schema Check' })
      .onConflictDoNothing();

    await db
      .insert(profiles)
      .values({ id: 'user_schema_check', byokGeminiKey: 'gem_test', byokMuseKey: 'muse_test' })
      .onConflictDoUpdate({
        target: profiles.id,
        set: { byokMuseKey: 'muse_test' },
      });

    const [prof] = await db
      .select({ byokMuseKey: profiles.byokMuseKey })
      .from(profiles)
      .where(eq(profiles.id, 'user_schema_check'));
    assert.strictEqual(prof.byokMuseKey, 'muse_test');

    await db
      .insert(canonicalAnswers)
      .values({
        id: 'canon_test_1',
        questionHash: 'hash_test_1',
        question: 'Who is the Logos?',
        answerJson: { summary: 'Christ the eternal Word' },
        embedding: '[0.01,0.02]',
      })
      .onConflictDoNothing();

    const [canon] = await db
      .select({ embedding: canonicalAnswers.embedding })
      .from(canonicalAnswers)
      .where(eq(canonicalAnswers.id, 'canon_test_1'));
    assert.strictEqual(canon.embedding, '[0.01,0.02]');
  });

  test('BYOK AES-256-GCM encryption at rest round-trips and preserves legacy values', () => {
    const rawKey = 'AIzaSyTestSecretKey1234567890';
    const encrypted = encryptByokKey(rawKey);
    assert.ok(encrypted && encrypted.startsWith('enc:v1:'), 'Expected encrypted envelope prefix');
    assert.notStrictEqual(encrypted, rawKey);
    assert.strictEqual(decryptByokKey(encrypted), rawKey);
    assert.strictEqual(decryptByokKey('legacy_plain_key'), 'legacy_plain_key');
    assert.strictEqual(decryptByokKey(null), null);
  });

  test('POST /api/notes upserts by (userId, verseRef) without creating keystroke duplicates and deletes by reference', async () => {
    process.env.JWT_SECRET = process.env.JWT_SECRET || 'test-jwt-secret-for-bibledesk-suite';
    const token = await signAuthToken({ id: 'user_upsert_test', email: 'upsert@example.com', name: 'Upsert Tester' });
    const headers = { 'Content-Type': 'application/json', Authorization: `Bearer ${token}` };

    const firstRes = await postNote(
      new NextRequest('http://localhost:3000/api/notes', {
        method: 'POST',
        headers,
        body: JSON.stringify({ verseRef: 'Ephesians 2:8', content: 'For by grace' }),
      })
    );
    const firstData = await firstRes.json();
    assert.strictEqual(firstRes.status, 200);

    const secondRes = await postNote(
      new NextRequest('http://localhost:3000/api/notes', {
        method: 'POST',
        headers,
        body: JSON.stringify({ verseRef: 'Ephesians 2:8', content: 'For by grace you have been saved through faith.' }),
      })
    );
    const secondData = await secondRes.json();
    assert.strictEqual(secondRes.status, 200);
    assert.strictEqual(secondData.note.id, firstData.note.id, 'Repeated saves for same verseRef must reuse note ID');

    const listRes = await getNotes(
      new NextRequest('http://localhost:3000/api/notes?reference=Ephesians%202:8', {
        headers: { Authorization: `Bearer ${token}` },
      })
    );
    const listData = await listRes.json();
    assert.strictEqual(listData.notes.length, 1, 'Must have exactly 1 note for Ephesians 2:8');
    assert.strictEqual(listData.notes[0].content, 'For by grace you have been saved through faith.');

    // Delete by reference
    const delRes = await deleteNote(
      new NextRequest('http://localhost:3000/api/notes?reference=Ephesians%202:8', {
        method: 'DELETE',
        headers: { Authorization: `Bearer ${token}` },
      })
    );
    assert.strictEqual(delRes.status, 200);

    const afterDelRes = await getNotes(
      new NextRequest('http://localhost:3000/api/notes?reference=Ephesians%202:8', {
        headers: { Authorization: `Bearer ${token}` },
      })
    );
    const afterDelData = await afterDelRes.json();
    assert.strictEqual(afterDelData.notes.length, 0, 'Deleted note must be removed from DB');
  });

  test('GET /api/search merges full 66-book bundled Bible and GET /api/commentary parses multi-word books', async () => {
    // Search a phrase in Psalms 23 ("green pastures") that is not in the 910-verse Genesis 1 / John seed
    const searchRes = await getSearch(
      new NextRequest('http://localhost:3000/api/search?q=green%20pastures&type=scripture')
    );
    assert.strictEqual(searchRes.status, 200);
    const searchData = await searchRes.json();
    assert.ok(searchData.results.scripture.length > 0, 'Should find "green pastures" from bundled 66-book modules');
    assert.ok(searchData.results.scripture.some((v: any) => v.book === 'Psalms' && v.chapter === 23));

    // Commentary on multi-word book ("Song of Solomon 2:1")
    const commRes = await getCommentary(
      new NextRequest('http://localhost:3000/api/commentary?reference=Song%20of%20Solomon%202:1')
    );
    assert.strictEqual(commRes.status, 200);
    const commData = await commRes.json();
    assert.strictEqual(commData.success, true);
    assert.ok(
      commData.commentary.dimensions.scripture.title.includes('Song of Solomon 2:1'),
      'Multi-word book commentary title must be preserved'
    );
    assert.ok(
      commData.commentary.dimensions.original_language.title.includes('Biblical Hebrew'),
      'Song of Solomon must be recognized as an Old Testament Hebrew book'
    );
  });

  test('Enforces production guest isolation (localOnly without user_demo_01 fallback)', async () => {
    const env = process.env as Record<string, string | undefined>;
    const prevNodeEnv = env.NODE_ENV;
    const prevDatabaseUrl = env.DATABASE_URL;
    const prevSelfHosted = env.NEXT_PUBLIC_SELF_HOSTED;
    const prevCommunityMode = env.NEXT_PUBLIC_COMMUNITY_MODE;

    try {
      env.NODE_ENV = 'production';
      env.DATABASE_URL = 'postgresql://postgres:postgres@localhost:5432/bibledesk';
      delete env.NEXT_PUBLIC_SELF_HOSTED;
      delete env.NEXT_PUBLIC_COMMUNITY_MODE;

      const getNotesRes = await getNotes(new NextRequest('http://localhost:3000/api/notes'));
      assert.strictEqual(getNotesRes.status, 200);
      const getNotesData = await getNotesRes.json();
      assert.strictEqual(getNotesData.localOnly, true);
      assert.deepStrictEqual(getNotesData.notes, []);

      const postNotesRes = await postNote(
        new NextRequest('http://localhost:3000/api/notes', {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ verseRef: 'John 3:16', content: 'Guest note should not write to shared DB' }),
        })
      );
      assert.strictEqual(postNotesRes.status, 401);

      const getCollsRes = await getCollections(new NextRequest('http://localhost:3000/api/collections'));
      assert.strictEqual(getCollsRes.status, 200);
      const getCollsData = await getCollsRes.json();
      assert.strictEqual(getCollsData.localOnly, true);
      assert.deepStrictEqual(getCollsData.collections, []);
    } finally {
      if (prevNodeEnv === undefined) delete env.NODE_ENV;
      else env.NODE_ENV = prevNodeEnv;

      if (prevDatabaseUrl === undefined) delete env.DATABASE_URL;
      else env.DATABASE_URL = prevDatabaseUrl;

      if (prevSelfHosted === undefined) delete env.NEXT_PUBLIC_SELF_HOSTED;
      else env.NEXT_PUBLIC_SELF_HOSTED = prevSelfHosted;

      if (prevCommunityMode === undefined) delete env.NEXT_PUBLIC_COMMUNITY_MODE;
      else env.NEXT_PUBLIC_COMMUNITY_MODE = prevCommunityMode;
    }
  });

  test('POST /api/byok/validate verifies API key format and rejecting invalid input', async () => {
    // 1. Rejects short/empty key
    const resBad = await postValidateByok(
      new NextRequest('http://localhost:3000/api/byok/validate', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ apiKey: 'short', provider: 'gemini' }),
      })
    );
    assert.strictEqual(resBad.status, 400);
    const dataBad = await resBad.json();
    assert.strictEqual(dataBad.valid, false);

    // 2. Accepts Muse token format
    const resMuse = await postValidateByok(
      new NextRequest('http://localhost:3000/api/byok/validate', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ apiKey: 'muse_test_token_valid_1234567890', provider: 'muse' }),
      })
    );
    assert.strictEqual(resMuse.status, 200);
    const dataMuse = await resMuse.json();
    assert.strictEqual(dataMuse.valid, true);
    assert.strictEqual(dataMuse.provider, 'muse');
  });
});
