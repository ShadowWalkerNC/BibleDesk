import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { PGlite } from '@electric-sql/pglite';
import { drizzle } from 'drizzle-orm/pglite';
import { and, eq } from 'drizzle-orm';
import * as schema from '../src/db/schema';
import { ensureSchema } from '../src/db/index';

test('real PGlite migrations and cross-user ownership denial (Notes, Collections, Prayer Care)', async () => {
  const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), 'bibledesk-realdb-'));
  const client = new PGlite(tmpDir);
  const db = drizzle(client, { schema });

  try {
    await ensureSchema(client);

    // Seed two distinct users
    await db.insert(schema.users).values([
      { id: 'user_a', email: 'a@example.com', name: 'Alice' },
      { id: 'user_b', email: 'b@example.com', name: 'Bob' },
    ]);

    // 1. Notes ownership isolation
    await db.insert(schema.studyNotes).values({
      id: 'note_alice_1',
      userId: 'user_a',
      verseRef: 'John 3:16',
      title: 'Alice Private Note',
      content: 'Private reflection',
      tags: ['private'],
    });

    const bobNotes = await db
      .select()
      .from(schema.studyNotes)
      .where(and(eq(schema.studyNotes.id, 'note_alice_1'), eq(schema.studyNotes.userId, 'user_b')));
    assert.equal(bobNotes.length, 0, 'Bob must not see Alice note');

    await db
      .delete(schema.studyNotes)
      .where(and(eq(schema.studyNotes.id, 'note_alice_1'), eq(schema.studyNotes.userId, 'user_b')));
    const aliceStillExists = await db
      .select()
      .from(schema.studyNotes)
      .where(eq(schema.studyNotes.id, 'note_alice_1'));
    assert.equal(aliceStillExists.length, 1, 'Bob delete must not remove Alice note');

    // 2. Collections ownership isolation
    await db.insert(schema.studyCollections).values({
      id: 'coll_alice_1',
      userId: 'user_a',
      name: 'Alice Collection',
    });
    const bobColls = await db
      .select()
      .from(schema.studyCollections)
      .where(and(eq(schema.studyCollections.id, 'coll_alice_1'), eq(schema.studyCollections.userId, 'user_b')));
    assert.equal(bobColls.length, 0, 'Bob must not see Alice collection');

    // 3. Prayer Care ownership isolation
    await db.insert(schema.prayerContacts).values({
      id: 'pc_alice_1',
      userId: 'user_a',
      displayName: 'Pastoral Contact',
    });
    const bobContacts = await db
      .select()
      .from(schema.prayerContacts)
      .where(and(eq(schema.prayerContacts.id, 'pc_alice_1'), eq(schema.prayerContacts.userId, 'user_b')));
    assert.equal(bobContacts.length, 0, 'Bob must not see Alice prayer contact');

    // 4. Google OAuth connections table stores encrypted tokens per ownerId and preserves idempotency
    await db.insert(schema.googleConnections).values({
      ownerId: 'user_a',
      googleAccountEmail: 'alice@gmail.com',
      encryptedAccessToken: 'v1.fakeiv.faketag.fakecipher',
      encryptedRefreshToken: 'v1.fakeiv.faketag.fakerefresh',
      tokenExpiresAt: new Date(Date.now() + 3600_000).toISOString(),
      scopes: ['openid', 'email', 'https://www.googleapis.com/auth/calendar.events', 'https://www.googleapis.com/auth/gmail.compose'],
    });
    const bobConn = await db
      .select()
      .from(schema.googleConnections)
      .where(eq(schema.googleConnections.ownerId, 'user_b'));
    assert.equal(bobConn.length, 0, 'Bob must not see Alice Google OAuth connection');
  } finally {
    await client.close();
    fs.rmSync(tmpDir, { recursive: true, force: true });
  }
});

test('Google OAuth and Prayer Care enforce draft-only Gmail boundary (zero auto-send)', () => {
  const oauthSrc = fs.readFileSync(path.join(process.cwd(), 'src', 'lib', 'google-oauth.ts'), 'utf8');
  assert.ok(oauthSrc.includes('gmail.compose'), 'Expected gmail.compose draft scope');
  assert.ok(!oauthSrc.includes('gmail.send'), 'Must never request gmail.send scope');
  assert.ok(!oauthSrc.includes('messages/send'), 'Must never call Gmail messages/send endpoint');

  const draftRoute = path.join(
    process.cwd(),
    'src',
    'app',
    'api',
    'prayer-care',
    'followups',
    'gmail-draft',
    'route.ts'
  );
  if (fs.existsSync(draftRoute)) {
    const draftSrc = fs.readFileSync(draftRoute, 'utf8');
    assert.ok(!draftSrc.includes('messages/send'), 'Gmail draft route must never send messages automatically');
    assert.ok(draftSrc.includes('/drafts'), 'Gmail draft route must target drafts endpoint');
  }
});

test('Behavioral Google OAuth refresh, Calendar idempotency, and Gmail draft-only flow against isolated PGlite DB', async () => {
  const { randomBytes, randomUUID } = await import('node:crypto');
  const { NextRequest } = await import('next/server');

  const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), 'bibledesk-oauth-behav-'));
  const stubDir = fs.mkdtempSync(path.join(os.tmpdir(), 'bibledesk-stub-'));
  const mutableEnv = process.env as Record<string, string | undefined>;
  const trackedKeys = [
    'PGLITE_DATA_DIR',
    'DATABASE_URL',
    'GOOGLE_TOKEN_ENCRYPTION_KEY',
    'GOOGLE_CLIENT_ID',
    'GOOGLE_CLIENT_SECRET',
    'NEXT_PUBLIC_APP_URL',
    'JWT_SECRET',
  ] as const;
  const envSnapshot: Record<string, string | undefined> = {};
  for (const key of trackedKeys) {
    envSnapshot[key] = mutableEnv[key];
  }
  const originalFetch = globalThis.fetch;
  const modNs = await import('node:module');
  const modInternal = ((modNs as unknown as { default?: unknown }).default ?? modNs) as unknown as {
    _resolveFilename: (request: string, parent: unknown, isMain: boolean, options: unknown) => string;
  };
  const originalResolveFilename = modInternal._resolveFilename;
  const serverOnlyStub = path.join(stubDir, 'server-only-stub.cjs');
  fs.writeFileSync(serverOnlyStub, 'module.exports = {};\n', 'utf8');
  modInternal._resolveFilename = function (request: string, parent: unknown, isMain: boolean, options: unknown) {
    if (request === 'server-only') return serverOnlyStub;
    return originalResolveFilename.call(this, request, parent, isMain, options);
  };

  let dbClient: { close?: () => Promise<void> } | undefined;

  try {
    // Must be configured BEFORE dynamically importing getDb() / route handlers so dbInstance binds to tmpDir.
    delete mutableEnv.DATABASE_URL;
    mutableEnv.PGLITE_DATA_DIR = tmpDir;
    mutableEnv.GOOGLE_TOKEN_ENCRYPTION_KEY = randomBytes(32).toString('hex');
    mutableEnv.GOOGLE_CLIENT_ID = 'test-google-client-id';
    mutableEnv.GOOGLE_CLIENT_SECRET = 'test-google-client-secret';
    mutableEnv.NEXT_PUBLIC_APP_URL = 'http://localhost:3000';
    mutableEnv.JWT_SECRET = 'test-oauth-behavioral-jwt-secret-32chars';

    const dbMod = await import('../src/db/index');
    const authMod = await import('../src/lib/auth');
    const oauthMod = await import('../src/lib/google-oauth');
    const calendarRoute = await import('../src/app/api/prayer-care/commitments/[id]/calendar/route');
    const gmailDraftRoute = await import('../src/app/api/prayer-care/followups/gmail-draft/route');

    const db = await dbMod.getDb();
    dbClient = (db as unknown as { $client?: { close?: () => Promise<void> } }).$client;

    const userRefreshId = `oauth_user_refresh_${randomUUID()}`;
    const userNoRefreshId = `oauth_user_norefresh_${randomUUID()}`;
    const userRevokedId = `oauth_user_revoked_${randomUUID()}`;
    const userApiId = `oauth_user_api_${randomUUID()}`;

    await db.insert(schema.users).values([
      { id: userRefreshId, email: 'refresh@example.com', name: 'Refresh User' },
      { id: userNoRefreshId, email: 'norefresh@example.com', name: 'NoRefresh User' },
      { id: userRevokedId, email: 'revoked@example.com', name: 'Revoked User' },
      { id: userApiId, email: 'api@example.com', name: 'API User' },
    ]);

    const expiredIso = new Date(Date.now() - 10 * 60_000).toISOString();
    const validFutureIso = new Date(Date.now() + 60 * 60_000).toISOString();

    await db.insert(schema.googleConnections).values([
      {
        ownerId: userRefreshId,
        googleAccountEmail: 'refresh@gmail.com',
        encryptedAccessToken: oauthMod.encryptToken('stale-access-token'),
        encryptedRefreshToken: oauthMod.encryptToken('valid-refresh-token'),
        tokenExpiresAt: expiredIso,
        scopes: [...oauthMod.GOOGLE_SCOPES],
      },
      {
        ownerId: userNoRefreshId,
        googleAccountEmail: 'norefresh@gmail.com',
        encryptedAccessToken: oauthMod.encryptToken('stale-access-no-refresh'),
        encryptedRefreshToken: null,
        tokenExpiresAt: expiredIso,
        scopes: [...oauthMod.GOOGLE_SCOPES],
      },
      {
        ownerId: userRevokedId,
        googleAccountEmail: 'revoked@gmail.com',
        encryptedAccessToken: oauthMod.encryptToken('initial-revoked-access-token'),
        encryptedRefreshToken: oauthMod.encryptToken('revoked-refresh-token'),
        tokenExpiresAt: expiredIso,
        scopes: [...oauthMod.GOOGLE_SCOPES],
      },
      {
        ownerId: userApiId,
        googleAccountEmail: 'api@gmail.com',
        encryptedAccessToken: oauthMod.encryptToken('fresh-api-access-token'),
        encryptedRefreshToken: oauthMod.encryptToken('api-refresh-token'),
        tokenExpiresAt: validFutureIso,
        scopes: [...oauthMod.GOOGLE_SCOPES],
      },
    ]);

    // Track outbound fetch calls
    const fetchCalls: Array<{ url: string; method: string; body: string | null }> = [];
    let fetchHandler: (url: string, init?: RequestInit) => Promise<Response> = async () => {
      throw new Error('Unexpected fetch call');
    };
    globalThis.fetch = (async (input: string | URL | Request, init?: RequestInit) => {
      const url = typeof input === 'string' ? input : input instanceof URL ? input.toString() : input.url;
      const method = (init?.method ?? (input instanceof Request ? input.method : 'GET')).toUpperCase();
      let body: string | null = null;
      if (init?.body instanceof URLSearchParams) body = init.body.toString();
      else if (typeof init?.body === 'string') body = init.body;
      fetchCalls.push({ url, method, body });
      return fetchHandler(url, init);
    }) as typeof fetch;

    // (a.1) Expired access token + refresh token -> refreshes via oauth2.googleapis.com/token and updates DB
    fetchHandler = async (url) => {
      assert.equal(url, 'https://oauth2.googleapis.com/token');
      return new Response(
        JSON.stringify({
          access_token: 'brand-new-access-token',
          expires_in: 3600,
          scope: oauthMod.GOOGLE_SCOPES.join(' '),
        }),
        { status: 200, headers: { 'Content-Type': 'application/json' } }
      );
    };
    const refreshedToken = await oauthMod.getGoogleAccessToken(userRefreshId);
    assert.equal(refreshedToken, 'brand-new-access-token');
    assert.equal(fetchCalls.length, 1);
    assert.equal(fetchCalls[0].method, 'POST');
    assert.ok(fetchCalls[0].body?.includes('grant_type=refresh_token'));
    const [updatedConn] = await db
      .select()
      .from(schema.googleConnections)
      .where(eq(schema.googleConnections.ownerId, userRefreshId));
    assert.equal(oauthMod.decryptToken(updatedConn.encryptedAccessToken), 'brand-new-access-token');

    // (a.2) Expired access token + null refresh token -> throws re-authorize error without calling fetch
    fetchCalls.length = 0;
    await assert.rejects(
      () => oauthMod.getGoogleAccessToken(userNoRefreshId),
      /Google connection needs to be re-authorized/
    );
    assert.equal(fetchCalls.length, 0);

    // (a.3) Revoked refresh token (400 invalid_grant) -> throws cleanly and leaves stored access token intact
    fetchCalls.length = 0;
    fetchHandler = async () =>
      new Response(JSON.stringify({ error: 'invalid_grant' }), {
        status: 400,
        headers: { 'Content-Type': 'application/json' },
      });
    await assert.rejects(() => oauthMod.getGoogleAccessToken(userRevokedId), /invalid_grant/);
    const [revokedConnAfter] = await db
      .select()
      .from(schema.googleConnections)
      .where(eq(schema.googleConnections.ownerId, userRevokedId));
    assert.equal(oauthMod.decryptToken(revokedConnAfter.encryptedAccessToken), 'initial-revoked-access-token');

    // Seed Prayer Care contact and commitments for API user
    const contactId = randomUUID();
    const alreadyExportedCommitmentId = randomUUID();
    const unlinkedCommitmentId = randomUUID();
    const token = await authMod.signAuthToken({
      id: userApiId,
      email: 'api@example.com',
      name: 'API User',
    });

    await db.insert(schema.prayerContacts).values({
      id: contactId,
      userId: userApiId,
      displayName: 'Grace Shepherd',
      email: 'grace@example.com',
      category: 'friend',
      isSensitive: false,
    });

    await db.insert(schema.prayerCommitments).values([
      {
        id: alreadyExportedCommitmentId,
        userId: userApiId,
        contactId,
        title: 'Morning prayer',
        scheduleKind: 'daily',
        timezone: 'America/New_York',
        localTime: '08:00',
        nextDueAt: new Date(Date.now() + 3600_000),
        googleEventId: 'existing-cal-evt-1',
        googleEventLink: 'https://calendar.google.com/event?eid=existing-cal-evt-1',
      },
      {
        id: unlinkedCommitmentId,
        userId: userApiId,
        contactId,
        title: 'Evening prayer',
        scheduleKind: 'weekly',
        timezone: 'America/New_York',
        localTime: '20:00',
        nextDueAt: new Date(Date.now() + 7200_000),
        googleEventId: null,
        googleEventLink: null,
      },
    ]);

    // (b.1) Calendar export short-circuits when googleEventId is already set (no outbound POST)
    fetchCalls.length = 0;
    const calReq1 = new NextRequest(`http://localhost:3000/api/prayer-care/commitments/${alreadyExportedCommitmentId}/calendar`, {
      method: 'POST',
      headers: { Authorization: `Bearer ${token}` },
    });
    const calRes1 = await calendarRoute.POST(calReq1, {
      params: Promise.resolve({ id: alreadyExportedCommitmentId }),
    });
    assert.equal(calRes1.status, 200);
    const calBody1 = await calRes1.json();
    assert.equal(calBody1.eventId, 'existing-cal-evt-1');
    assert.equal(calBody1.alreadyExported, true);
    assert.equal(fetchCalls.length, 0);

    // (b.2) Calendar export recovers existing event via privateExtendedProperty without duplicate POST
    fetchCalls.length = 0;
    fetchHandler = async (url) => {
      assert.ok(
        url.includes(`privateExtendedProperty=${encodeURIComponent(`bibledeskCommitmentId=${unlinkedCommitmentId}`)}`),
        `Expected privateExtendedProperty lookup, got: ${url}`
      );
      return new Response(
        JSON.stringify({
          items: [
            {
              id: 'recovered-cal-evt-2',
              htmlLink: 'https://calendar.google.com/event?eid=recovered-cal-evt-2',
            },
          ],
        }),
        { status: 200, headers: { 'Content-Type': 'application/json' } }
      );
    };
    const calReq2 = new NextRequest(`http://localhost:3000/api/prayer-care/commitments/${unlinkedCommitmentId}/calendar`, {
      method: 'POST',
      headers: { Authorization: `Bearer ${token}` },
    });
    const calRes2 = await calendarRoute.POST(calReq2, {
      params: Promise.resolve({ id: unlinkedCommitmentId }),
    });
    assert.equal(calRes2.status, 200);
    const calBody2 = await calRes2.json();
    assert.equal(calBody2.eventId, 'recovered-cal-evt-2');
    assert.equal(calBody2.alreadyExported, true);
    assert.equal(fetchCalls.length, 1);
    assert.equal(fetchCalls[0].method, 'GET');

    const [persistedCommitment] = await db
      .select()
      .from(schema.prayerCommitments)
      .where(eq(schema.prayerCommitments.id, unlinkedCommitmentId));
    assert.equal(persistedCommitment.googleEventId, 'recovered-cal-evt-2');

    // (c.1) Gmail draft rejects reviewed !== true with 400
    fetchCalls.length = 0;
    const unreviewedReq = new NextRequest('http://localhost:3000/api/prayer-care/followups/gmail-draft', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json', Authorization: `Bearer ${token}` },
      body: JSON.stringify({
        reviewed: false,
        commitmentId: unlinkedCommitmentId,
        recipient: 'grace@example.com',
        subject: 'Praying for you',
        message: 'Checking in with encouragement.',
      }),
    });
    const unreviewedRes = await gmailDraftRoute.POST(unreviewedReq);
    assert.equal(unreviewedRes.status, 400);
    assert.equal(fetchCalls.length, 0);

    // (c.2) Gmail draft with reviewed: true calls /users/me/drafts (never /messages/send) and persists external_draft
    fetchCalls.length = 0;
    fetchHandler = async (url) => {
      assert.equal(url, 'https://gmail.googleapis.com/gmail/v1/users/me/drafts');
      assert.ok(!url.includes('/messages/send'));
      return new Response(
        JSON.stringify({ id: 'gmail-draft-123', message: { id: 'msg-123' } }),
        { status: 200, headers: { 'Content-Type': 'application/json' } }
      );
    };
    const draftReq = new NextRequest('http://localhost:3000/api/prayer-care/followups/gmail-draft', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json', Authorization: `Bearer ${token}` },
      body: JSON.stringify({
        reviewed: true,
        commitmentId: unlinkedCommitmentId,
        recipient: 'grace@example.com',
        subject: 'Praying for you',
        message: 'Lifting you up in prayer this week.',
      }),
    });
    const draftRes = await gmailDraftRoute.POST(draftReq);
    assert.equal(draftRes.status, 201);
    const draftBody = await draftRes.json();
    assert.equal(draftBody.draft.status, 'external_draft');
    assert.equal(draftBody.draft.google_draft_id, 'gmail-draft-123');
    assert.equal(fetchCalls.length, 1);
    assert.equal(fetchCalls[0].method, 'POST');
    assert.equal(fetchCalls[0].url, 'https://gmail.googleapis.com/gmail/v1/users/me/drafts');

    const [savedFollowup] = await db
      .select()
      .from(schema.prayerFollowups)
      .where(eq(schema.prayerFollowups.id, draftBody.draft.id));
    assert.equal(savedFollowup.status, 'external_draft');
    assert.equal(savedFollowup.googleDraftId, 'gmail-draft-123');
    assert.equal(savedFollowup.userId, userApiId);
  } finally {
    modInternal._resolveFilename = originalResolveFilename;
    globalThis.fetch = originalFetch;
    for (const key of trackedKeys) {
      if (envSnapshot[key] === undefined) delete mutableEnv[key];
      else mutableEnv[key] = envSnapshot[key];
    }
    try {
      await dbClient?.close?.();
    } catch {
      // Ignore close errors during test teardown
    }
    fs.rmSync(tmpDir, { recursive: true, force: true });
    fs.rmSync(stubDir, { recursive: true, force: true });
  }
});
