import { createCipheriv, createDecipheriv, createHash, randomBytes } from 'crypto';

const ENVELOPE_PREFIX = 'enc:v1:';
const HEX_KEY_PATTERN = /^[0-9a-fA-F]{64}$/;
const STRICT_BASE64_PATTERN = /^[A-Za-z0-9+/]+={0,2}$/;
const DEV_FALLBACK_KEY = 'bibledesk-local-dev-byok-fallback-key';

function isProduction(): boolean {
  return process.env.NODE_ENV === 'production';
}

function getDedicatedRawSecret(): string | null {
  const byok = process.env.BYOK_ENCRYPTION_KEY?.trim();
  if (byok) return byok;
  const google = process.env.GOOGLE_TOKEN_ENCRYPTION_KEY?.trim();
  if (google) return google;
  return null;
}

/**
 * Parses a strict 32-byte base64 key (matching `google-oauth.ts`).
 * Rejects strings with illegal characters or non-canonical padding.
 */
function tryDecodeStrictBase64Key(raw: string): Buffer | null {
  if (!raw || raw.length % 4 !== 0 || !STRICT_BASE64_PATTERN.test(raw)) {
    return null;
  }
  const buf = Buffer.from(raw, 'base64');
  if (buf.length !== 32) return null;
  if (buf.toString('base64') !== raw) return null;
  return buf;
}

function deriveDedicatedKey(raw: string): Buffer | null {
  if (HEX_KEY_PATTERN.test(raw)) {
    return Buffer.from(raw, 'hex');
  }
  return tryDecodeStrictBase64Key(raw);
}

/**
 * Write-path key resolver.
 * - Prefers `BYOK_ENCRYPTION_KEY`, falling back to `GOOGLE_TOKEN_ENCRYPTION_KEY`.
 * - Accepts 64-char hex or strict canonical 32-byte base64 (matching `google-oauth.ts`).
 * - In production, **fails closed** if unset or malformed (never falls back to
 *   `JWT_SECRET`, `NEXTAUTH_SECRET`, or hardcoded dev keys).
 * - Outside production, hashes arbitrary non-empty strings or uses the local dev fallback.
 */
export function getWriteKey(): Buffer {
  const raw = getDedicatedRawSecret();

  if (isProduction()) {
    if (!raw) {
      throw new Error(
        '[BYOK] Encryption unavailable in production: set BYOK_ENCRYPTION_KEY or GOOGLE_TOKEN_ENCRYPTION_KEY (64-hex or 32-byte base64).'
      );
    }
    const parsed = deriveDedicatedKey(raw);
    if (!parsed) {
      throw new Error(
        '[BYOK] Invalid encryption key format in production: expected 64-hex characters or strict 32-byte base64.'
      );
    }
    return parsed;
  }

  if (raw) {
    return deriveDedicatedKey(raw) ?? createHash('sha256').update(raw, 'utf8').digest();
  }

  const devSecret =
    process.env.JWT_SECRET?.trim() ||
    process.env.NEXTAUTH_SECRET?.trim() ||
    DEV_FALLBACK_KEY;

  if (HEX_KEY_PATTERN.test(devSecret)) {
    return Buffer.from(devSecret, 'hex');
  }
  return createHash('sha256').update(devSecret, 'utf8').digest();
}

/**
 * Read-path key candidates ordered from newest canonical write key to legacy
 * SHA-256-of-UTF8 derivations so ciphertexts encrypted prior to key-format
 * unification or rotation remain readable.
 */
export function getReadKeys(): Buffer[] {
  const keys: Buffer[] = [];
  const seen = new Set<string>();
  const pushKey = (key: Buffer | null) => {
    if (!key) return;
    const fp = key.toString('hex');
    if (seen.has(fp)) return;
    seen.add(fp);
    keys.push(key);
  };

  try {
    pushKey(getWriteKey());
  } catch {
    // Allow read attempts with remaining dedicated legacy derivations below
  }

  const byok = process.env.BYOK_ENCRYPTION_KEY?.trim();
  const google = process.env.GOOGLE_TOKEN_ENCRYPTION_KEY?.trim();
  for (const raw of [byok, google]) {
    if (!raw) continue;
    pushKey(deriveDedicatedKey(raw));
    pushKey(createHash('sha256').update(raw, 'utf8').digest());
  }

  if (!isProduction()) {
    for (const raw of [
      process.env.JWT_SECRET?.trim(),
      process.env.NEXTAUTH_SECRET?.trim(),
      DEV_FALLBACK_KEY,
    ]) {
      if (!raw) continue;
      if (HEX_KEY_PATTERN.test(raw)) {
        pushKey(Buffer.from(raw, 'hex'));
      }
      pushKey(createHash('sha256').update(raw, 'utf8').digest());
    }
  }

  return keys;
}

/**
 * Encrypts a user-provided BYOK API key (Gemini or Muse) with AES-256-GCM at rest.
 *
 * @throws In production when no valid dedicated encryption key is configured.
 */
export function encryptByokKey(plain: string | null | undefined): string | null {
  const trimmed = plain?.trim();
  if (!trimmed) return null;
  if (trimmed.startsWith(ENVELOPE_PREFIX)) return trimmed;

  const iv = randomBytes(12);
  const cipher = createCipheriv('aes-256-gcm', getWriteKey(), iv);
  const encrypted = Buffer.concat([cipher.update(trimmed, 'utf8'), cipher.final()]);
  const tag = cipher.getAuthTag();

  return `${ENVELOPE_PREFIX}${iv.toString('base64url')}.${tag.toString('base64url')}.${encrypted.toString('base64url')}`;
}

/**
 * Decrypts an AES-256-GCM encrypted BYOK key, trying the canonical write key
 * followed by legacy rotation-compatible derivations. Returns plaintext values
 * lacking the envelope prefix unchanged for backwards compatibility.
 */
export function decryptByokKey(stored: string | null | undefined): string | null {
  const trimmed = stored?.trim();
  if (!trimmed) return null;
  if (!trimmed.startsWith(ENVELOPE_PREFIX)) return trimmed;

  const payload = trimmed.slice(ENVELOPE_PREFIX.length);
  const [ivB64, tagB64, cipherB64] = payload.split('.');
  if (!ivB64 || !tagB64 || !cipherB64) return null;

  const iv = Buffer.from(ivB64, 'base64url');
  const tag = Buffer.from(tagB64, 'base64url');
  const ciphertext = Buffer.from(cipherB64, 'base64url');

  for (const key of getReadKeys()) {
    try {
      const decipher = createDecipheriv('aes-256-gcm', key, iv);
      decipher.setAuthTag(tag);
      const decrypted = Buffer.concat([decipher.update(ciphertext), decipher.final()]);
      return decrypted.toString('utf8');
    } catch {
      // Try next candidate key
    }
  }

  return null;
}
