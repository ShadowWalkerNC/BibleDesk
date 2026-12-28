import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { resolveDbSslConfig } from '../src/db/index';

test('resolveDbSslConfig disables SSL only for local hosts or explicit sslmode=disable', () => {
  assert.equal(resolveDbSslConfig('postgres://u:p@localhost:5432/db', {}), false);
  assert.equal(resolveDbSslConfig('postgres://u:p@127.0.0.1:5432/db', {}), false);
  assert.equal(resolveDbSslConfig('postgres://u:p@[::1]:5432/db', {}), false);
  assert.equal(resolveDbSslConfig('postgres://u:p@db.internal:5432/db?sslmode=disable', {}), false);
});

test('resolveDbSslConfig enforces rejectUnauthorized: true for remote hosts including sneaky localhost substrings', () => {
  assert.deepEqual(
    resolveDbSslConfig('postgres://u:p@localhost.evil.example:5432/db', {}),
    { rejectUnauthorized: true }
  );
  assert.deepEqual(
    resolveDbSslConfig('postgres://u:p@postgres.railway.internal:5432/railway?user=localhost', {}),
    { rejectUnauthorized: true }
  );
});

test('resolveDbSslConfig loads CA from DB_SSL_CA_PEM and DB_SSL_CA_FILE', () => {
  const inline = resolveDbSslConfig('postgres://u:p@db.example.com:5432/db', {
    DB_SSL_CA_PEM: 'LINE1\\nLINE2',
  });
  assert.deepEqual(inline, { rejectUnauthorized: true, ca: 'LINE1\nLINE2' });

  const tmp = path.join(os.tmpdir(), `bibledesk-ca-${Date.now()}.pem`);
  fs.writeFileSync(tmp, 'FAKE-CA-CERT', 'utf8');
  try {
    const fromFile = resolveDbSslConfig('postgres://u:p@db.example.com:5432/db', {
      DB_SSL_CA_FILE: tmp,
    });
    assert.deepEqual(fromFile, { rejectUnauthorized: true, ca: 'FAKE-CA-CERT' });
  } finally {
    fs.unlinkSync(tmp);
  }
});

test('resolveDbSslConfig rejects invalid URLs', () => {
  assert.throws(() => resolveDbSslConfig('not a url', {}), /Invalid DATABASE_URL/);
});

test('resolveDbSslConfig allows Railway managed Postgres self-signed TLS only inside Railway runtime', () => {
  assert.deepEqual(
    resolveDbSslConfig('postgres://u:p@postgres.railway.internal:5432/railway', {
      RAILWAY_ENVIRONMENT: 'production',
    }),
    { rejectUnauthorized: false }
  );
  assert.deepEqual(
    resolveDbSslConfig('postgres://u:p@roundhouse.proxy.rlwy.net:12345/railway', {
      RAILWAY_PROJECT_ID: 'proj-123',
    }),
    { rejectUnauthorized: false }
  );
  // Non-Railway remote hosts MUST still enforce strict TLS even inside Railway
  assert.deepEqual(
    resolveDbSslConfig('postgres://u:p@localhost.evil.example:5432/db', {
      RAILWAY_ENVIRONMENT: 'production',
    }),
    { rejectUnauthorized: true }
  );
});
