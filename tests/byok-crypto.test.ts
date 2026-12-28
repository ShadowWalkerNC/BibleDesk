import test from 'node:test';
import assert from 'node:assert/strict';
import { createCipheriv, createHash, randomBytes } from 'node:crypto';
import { encryptByokKey, decryptByokKey, getWriteKey } from '../src/lib/byok-crypto';

const MUTABLE_ENV = process.env as Record<string, string | undefined>;
const ENV_KEYS = [
  'NODE_ENV',
  'BYOK_ENCRYPTION_KEY',
  'GOOGLE_TOKEN_ENCRYPTION_KEY',
  'JWT_SECRET',
  'NEXTAUTH_SECRET',
] as const;

function withEnv(overrides: Partial<Record<(typeof ENV_KEYS)[number], string | undefined>>, fn: () => void) {
  const snapshot: Record<string, string | undefined> = {};
  for (const k of ENV_KEYS) {
    snapshot[k] = MUTABLE_ENV[k];
    if (k in overrides) {
      const val = overrides[k];
      if (val === undefined) delete MUTABLE_ENV[k];
      else MUTABLE_ENV[k] = val;
    }
  }
  try {
    fn();
  } finally {
    for (const k of ENV_KEYS) {
      if (snapshot[k] === undefined) delete MUTABLE_ENV[k];
      else MUTABLE_ENV[k] = snapshot[k];
    }
  }
}

test('byok-crypto fails closed in production when dedicated keys are unset even if JWT_SECRET is set', () => {
  withEnv(
    {
      NODE_ENV: 'production',
      BYOK_ENCRYPTION_KEY: undefined,
      GOOGLE_TOKEN_ENCRYPTION_KEY: undefined,
      JWT_SECRET: 'some-jwt-secret-that-must-not-be-used',
      NEXTAUTH_SECRET: 'some-nextauth-secret',
    },
    () => {
      assert.throws(() => getWriteKey(), /BYOK_ENCRYPTION_KEY|GOOGLE_TOKEN_ENCRYPTION_KEY/);
      assert.throws(() => encryptByokKey('AIzaTestKey12345678901234567890'), /BYOK_ENCRYPTION_KEY|GOOGLE_TOKEN_ENCRYPTION_KEY/);
    }
  );
});

test('byok-crypto fails closed in production on malformed dedicated key', () => {
  withEnv(
    {
      NODE_ENV: 'production',
      BYOK_ENCRYPTION_KEY: 'not-a-valid-hex-or-base64-key',
      GOOGLE_TOKEN_ENCRYPTION_KEY: undefined,
    },
    () => {
      assert.throws(() => encryptByokKey('AIzaTestKey12345678901234567890'), /Invalid encryption key format/);
    }
  );
});

test('byok-crypto accepts 64-hex and strict 32-byte base64 keys in production', () => {
  const hexKey = randomBytes(32).toString('hex');
  const b64Key = randomBytes(32).toString('base64');

  withEnv(
    {
      NODE_ENV: 'production',
      BYOK_ENCRYPTION_KEY: hexKey,
      GOOGLE_TOKEN_ENCRYPTION_KEY: undefined,
    },
    () => {
      const secret = 'AIzaSyTestRoundTripHexKey1234567890';
      const encrypted = encryptByokKey(secret);
      assert.ok(encrypted && encrypted.startsWith('enc:v1:'));
      assert.equal(decryptByokKey(encrypted), secret);
    }
  );

  withEnv(
    {
      NODE_ENV: 'production',
      BYOK_ENCRYPTION_KEY: undefined,
      GOOGLE_TOKEN_ENCRYPTION_KEY: b64Key,
    },
    () => {
      const secret = 'AIzaSyTestRoundTripB64Key1234567890';
      const encrypted = encryptByokKey(secret);
      assert.ok(encrypted && encrypted.startsWith('enc:v1:'));
      assert.deepEqual(getWriteKey(), Buffer.from(b64Key, 'base64'));
      assert.equal(decryptByokKey(encrypted), secret);
    }
  );
});

test('byok-crypto decrypts legacy SHA-256-of-base64 ciphertext during rotation', () => {
  const b64Key = randomBytes(32).toString('base64');
  const legacyKey = createHash('sha256').update(b64Key, 'utf8').digest();
  const iv = randomBytes(12);
  const cipher = createCipheriv('aes-256-gcm', legacyKey, iv);
  const plain = 'AIzaLegacyCiphertextKey1234567890';
  const encrypted = Buffer.concat([cipher.update(plain, 'utf8'), cipher.final()]);
  const tag = cipher.getAuthTag();
  const envelope = `enc:v1:${iv.toString('base64url')}.${tag.toString('base64url')}.${encrypted.toString('base64url')}`;

  withEnv(
    {
      NODE_ENV: 'production',
      BYOK_ENCRYPTION_KEY: undefined,
      GOOGLE_TOKEN_ENCRYPTION_KEY: b64Key,
    },
    () => {
      assert.equal(decryptByokKey(envelope), plain);
    }
  );
});
