import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { resolveDbSslConfig } from '../src/db/index';

const VALID_TEST_PEM = '-----BEGIN CERTIFICATE-----\nFAKE-CA-CERT\n-----END CERTIFICATE-----';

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

test('resolveDbSslConfig validates and loads CA from DB_SSL_CA_PEM and DB_SSL_CA_FILE', () => {
  const inline = resolveDbSslConfig('postgres://u:p@db.example.com:5432/db', {
    DB_SSL_CA_PEM: VALID_TEST_PEM.replace(/\n/g, '\\n'),
  });
  assert.deepEqual(inline, { rejectUnauthorized: true, ca: VALID_TEST_PEM });

  const tmp = path.join(os.tmpdir(), `bibledesk-ca-${Date.now()}.pem`);
  fs.writeFileSync(tmp, VALID_TEST_PEM, 'utf8');
  try {
    const fromFile = resolveDbSslConfig('postgres://u:p@db.example.com:5432/db', {
      DB_SSL_CA_FILE: tmp,
    });
    assert.deepEqual(fromFile, { rejectUnauthorized: true, ca: VALID_TEST_PEM });
  } finally {
    fs.unlinkSync(tmp);
  }
});

test('resolveDbSslConfig fails closed on invalid CA PEM or missing CA file', () => {
  assert.throws(
    () =>
      resolveDbSslConfig('postgres://u:p@db.example.com:5432/db', {
        DB_SSL_CA_PEM: 'NOT-A-VALID-CERT',
      }),
    /Invalid CA certificate PEM/
  );
  assert.throws(
    () =>
      resolveDbSslConfig('postgres://u:p@db.example.com:5432/db', {
        DB_SSL_CA_FILE: path.join(os.tmpdir(), `nonexistent-ca-${Date.now()}.pem`),
      })
  );
});

test('resolveDbSslConfig rejects invalid URLs', () => {
  assert.throws(() => resolveDbSslConfig('not a url', {}), /Invalid DATABASE_URL/);
});

test('resolveDbSslConfig keeps strict TLS on public endpoints and uses authenticated private mesh only on .railway.internal', () => {
  // Inside Railway without custom CA, authenticated private WireGuard mesh (.railway.internal) uses plain mesh transport (no rejectUnauthorized: false)
  assert.equal(
    resolveDbSslConfig('postgres://u:p@postgres.railway.internal:5432/railway', {
      RAILWAY_ENVIRONMENT: 'production',
    }),
    false
  );
  // Explicit strict sslmode on .railway.internal MUST still enforce strict TLS
  assert.deepEqual(
    resolveDbSslConfig('postgres://u:p@postgres.railway.internal:5432/railway?sslmode=verify-full', {
      RAILWAY_ENVIRONMENT: 'production',
    }),
    { rejectUnauthorized: true }
  );
  // Valid custom CA on .railway.internal MUST enforce strict TLS with that CA
  assert.deepEqual(
    resolveDbSslConfig('postgres://u:p@postgres.railway.internal:5432/railway', {
      RAILWAY_ENVIRONMENT: 'production',
      DB_SSL_CA_PEM: VALID_TEST_PEM,
    }),
    { rejectUnauthorized: true, ca: VALID_TEST_PEM }
  );
  // Public endpoints (including *.rlwy.net) MUST ALWAYS enforce strict TLS even inside Railway
  assert.deepEqual(
    resolveDbSslConfig('postgres://u:p@roundhouse.proxy.rlwy.net:12345/railway', {
      RAILWAY_ENVIRONMENT: 'production',
    }),
    { rejectUnauthorized: true }
  );
  assert.deepEqual(
    resolveDbSslConfig('postgres://u:p@localhost.evil.example:5432/db', {
      RAILWAY_ENVIRONMENT: 'production',
    }),
    { rejectUnauthorized: true }
  );
  // Verify zero occurrences of disabled TLS verification in runtime DB or migrator
  const dbSrc = fs.readFileSync(path.join(process.cwd(), 'src/db/index.ts'), 'utf8');
  const migSrc = fs.readFileSync(path.join(process.cwd(), 'scripts/migrate.mjs'), 'utf8');
  assert.equal(/rejectUnauthorized\s*:\s*false/.test(dbSrc), false);
  assert.equal(/rejectUnauthorized\s*:\s*false/.test(migSrc), false);
});
