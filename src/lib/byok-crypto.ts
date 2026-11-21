import { createCipheriv, createDecipheriv, createHash, randomBytes } from 'crypto';

const ENVELOPE_PREFIX = 'enc:v1:';

function getEncryptionKey(): Buffer {
  const rawSecret =
    process.env.GOOGLE_TOKEN_ENCRYPTION_KEY?.trim() ||
    process.env.JWT_SECRET?.trim() ||
    process.env.NEXTAUTH_SECRET?.trim() ||
    'bibledesk-local-dev-byok-fallback-key';

  if (/^[0-9a-fA-F]{64}$/.test(rawSecret)) {
    return Buffer.from(rawSecret, 'hex');
  }

  return createHash('sha256').update(rawSecret, 'utf8').digest();
}

/**
 * Encrypts a user-provided BYOK API key (Gemini or Muse) with AES-256-GCM at rest.
 */
export function encryptByokKey(plain: string | null | undefined): string | null {
  const trimmed = plain?.trim();
  if (!trimmed) return null;
  if (trimmed.startsWith(ENVELOPE_PREFIX)) return trimmed;

  const iv = randomBytes(12);
  const cipher = createCipheriv('aes-256-gcm', getEncryptionKey(), iv);
  const encrypted = Buffer.concat([cipher.update(trimmed, 'utf8'), cipher.final()]);
  const tag = cipher.getAuthTag();

  return `${ENVELOPE_PREFIX}${iv.toString('base64url')}.${tag.toString('base64url')}.${encrypted.toString('base64url')}`;
}

/**
 * Decrypts an AES-256-GCM encrypted BYOK key, or transparently returns legacy/test
 * plaintext values if they lack the envelope prefix.
 */
export function decryptByokKey(stored: string | null | undefined): string | null {
  const trimmed = stored?.trim();
  if (!trimmed) return null;
  if (!trimmed.startsWith(ENVELOPE_PREFIX)) return trimmed;

  try {
    const payload = trimmed.slice(ENVELOPE_PREFIX.length);
    const [ivB64, tagB64, cipherB64] = payload.split('.');
    if (!ivB64 || !tagB64 || !cipherB64) return null;

    const decipher = createDecipheriv(
      'aes-256-gcm',
      getEncryptionKey(),
      Buffer.from(ivB64, 'base64url')
    );
    decipher.setAuthTag(Buffer.from(tagB64, 'base64url'));
    const decrypted = Buffer.concat([
      decipher.update(Buffer.from(cipherB64, 'base64url')),
      decipher.final(),
    ]);
    return decrypted.toString('utf8');
  } catch {
    return null;
  }
}
