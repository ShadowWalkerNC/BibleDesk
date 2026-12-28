// BibleDesk — Rate Limiting via Railway PostgreSQL (Drizzle)
//
// SECURITY MODEL — fail-closed:
//  1. If the backing store errors, requests are DENIED, never allowed unlimited.
//     Deny-by-default is a deliberate choice: a silent misconfiguration must
//     never turn the limiter into a no-op gate.
//  2. Buckets are namespaced per feature: the bucket key is
//     sha256(namespace + ':' + identity + salt), so one feature's traffic
//     can neither starve nor pollute another's.
//  3. Client identity comes from getClientIp() below, which never trusts
//     the spoofable leftmost `x-forwarded-for` entry.
//  4. Counter increments execute atomically via a single SQL upsert/conditional
//     update so concurrent bursts cannot race past `limit`.

import crypto from 'crypto';
import { getDb } from '@/db';
import { rateLimits } from '@/db/schema';
import { sql } from 'drizzle-orm';

const DEFAULT_LIMIT = 15; // requests per window
const DEFAULT_WINDOW_MS = 60 * 60 * 1000; // 1 hour

const ASK_LIMIT = 5; // free server AI answers per window
const ASK_WINDOW_MS = 24 * 60 * 60 * 1000; // 1 day

// Ephemeral per-process CSPRNG salt used only when IP_HASH_SALT is unset.
// Avoids a predictable static salt ('bibledesk') across deployments.
const EPHEMERAL_PROCESS_SALT = crypto.randomBytes(32).toString('hex');

/**
 * Well-known per-feature buckets. Pass one of these as the `namespace`
 * option to checkRateLimit.
 */
export const RateLimitNamespace = {
  ask: 'ask',
  research: 'research',
  byokValidate: 'byok:validate',
  church: 'church',
  prayerEscalate: 'prayer:escalate',
  systemRepair: 'system:repair',
  mcp: 'mcp',
  v1: 'v1',
} as const;

export interface RateLimitOptions {
  namespace?: string;
  limit?: number;
  windowMs?: number;
}

export interface RateLimitResult {
  allowed: boolean;
  remaining: number;
  resetAt: Date;
}

export interface HasHeaders {
  headers: { get(name: string): string | null };
}

/**
 * Extract the client identity from request headers.
 * NEVER trusts the leftmost x-forwarded-for entry.
 */
export function getClientIp(req: HasHeaders): string {
  const realIp = req.headers.get('x-real-ip')?.trim();
  if (realIp) return realIp;
  const forwarded = req.headers.get('x-forwarded-for');
  if (forwarded) {
    const hops = forwarded
      .split(',')
      .map((h) => h.trim())
      .filter(Boolean);
    if (hops.length > 0) return hops[hops.length - 1];
  }
  return '127.0.0.1';
}

export function hashBucket(namespace: string, identity: string): string {
  const salt = process.env.IP_HASH_SALT?.trim() || EPHEMERAL_PROCESS_SALT;
  return crypto
    .createHash('sha256')
    .update(namespace + ':' + identity + ':' + salt)
    .digest('hex');
}

function denied(windowMs: number): RateLimitResult {
  return { allowed: false, remaining: 0, resetAt: new Date(Date.now() + windowMs) };
}

export async function checkRateLimit(
  identity: string,
  options: RateLimitOptions = {}
): Promise<RateLimitResult> {
  const namespace = options.namespace ?? 'default';
  const isAiBucket = namespace === RateLimitNamespace.ask || namespace === RateLimitNamespace.research;
  const limit = options.limit ?? (isAiBucket ? ASK_LIMIT : DEFAULT_LIMIT);
  const windowMs = options.windowMs ?? (isAiBucket ? ASK_WINDOW_MS : DEFAULT_WINDOW_MS);
  const now = new Date();
  const windowStartCutoff = new Date(now.getTime() - windowMs);

  try {
    const db = await getDb();
    const bucketKey = hashBucket(namespace, identity);

    // Atomic conditional upsert:
    // - Inserts count=1 if no row exists.
    // - Resets to count=1, window_start=now if the existing window expired.
    // - Increments count by 1 ONLY while count < limit.
    // Returns zero rows when the active window is already at or above limit.
    const rows = await db
      .insert(rateLimits)
      .values({
        id: bucketKey,
        namespace,
        count: 1,
        windowStart: now,
      })
      .onConflictDoUpdate({
        target: rateLimits.id,
        set: {
          count: sql`CASE WHEN ${rateLimits.windowStart} < ${windowStartCutoff} THEN 1 ELSE ${rateLimits.count} + 1 END`,
          windowStart: sql`CASE WHEN ${rateLimits.windowStart} < ${windowStartCutoff} THEN ${now} ELSE ${rateLimits.windowStart} END`,
          namespace,
        },
        setWhere: sql`${rateLimits.windowStart} < ${windowStartCutoff} OR ${rateLimits.count} < ${limit}`,
      })
      .returning();

    const updated = rows[0];
    if (!updated) {
      // Active window already hit limit — fetch windowStart only for accurate resetAt.
      const existingRows = await db
        .select({ windowStart: rateLimits.windowStart })
        .from(rateLimits)
        .where(sql`${rateLimits.id} = ${bucketKey}`)
        .limit(1);
      const start = existingRows[0]?.windowStart
        ? new Date(existingRows[0].windowStart)
        : now;
      return {
        allowed: false,
        remaining: 0,
        resetAt: new Date(start.getTime() + windowMs),
      };
    }

    const start = new Date(updated.windowStart);
    return {
      allowed: true,
      remaining: Math.max(0, limit - updated.count),
      resetAt: new Date(start.getTime() + windowMs),
    };
  } catch (err: unknown) {
    const message = err instanceof Error ? err.message : String(err);
    console.error('[rate-limit] DENY on backing store error:', message);
    return denied(windowMs);
  }
}
