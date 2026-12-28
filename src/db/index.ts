import path from 'path';
import fs from 'fs';
import type { NodePgDatabase } from 'drizzle-orm/node-postgres';
import type { PgliteDatabase } from 'drizzle-orm/pglite';
import * as schema from './schema';

/** Union of the two supported Drizzle backends (Railway PostgreSQL / embedded PGlite). */
export type BibleDeskDb = NodePgDatabase<typeof schema> | PgliteDatabase<typeof schema>;

let dbInstance: BibleDeskDb | null = null;

export type DbSslConfig = false | { rejectUnauthorized: true; ca?: string };

const LOCAL_DB_HOSTS = new Set(['localhost', '127.0.0.1', '::1', '[::1]']);
const STRICT_SSL_MODES = new Set(['require', 'verify-ca', 'verify-full']);

function validateCaPem(pem: string, source: string): string {
  const normalized = pem.replace(/\\n/g, '\n').trim();
  if (!normalized.includes('-----BEGIN CERTIFICATE-----')) {
    throw new Error(`[DB] Invalid CA certificate PEM in ${source}.`);
  }
  return normalized;
}

/**
 * Resolves TLS settings for a PostgreSQL connection URL.
 * - Never disables certificate verification globally.
 * - Validates and enforces `DB_SSL_CA_PEM` / `DB_SSL_CA_FILE` when provided.
 * - Uses Railway's authenticated private WireGuard mesh transport for `*.railway.internal`
 *   only when running inside Railway without an explicit SSL mode or custom CA.
 * - Enforces strict certificate verification (`rejectUnauthorized: true`) for ALL public
 *   endpoints (including `*.rlwy.net`) and all non-Railway remote hosts.
 */
export function resolveDbSslConfig(
  databaseUrl: string,
  env: Record<string, string | undefined> = process.env
): DbSslConfig {
  let parsed: URL;
  try {
    parsed = new URL(databaseUrl);
  } catch {
    throw new Error('[DB] Invalid DATABASE_URL format.');
  }

  const hostname = parsed.hostname.toLowerCase();
  const sslMode = parsed.searchParams.get('sslmode')?.toLowerCase();

  if (LOCAL_DB_HOSTS.has(hostname) || sslMode === 'disable') {
    return false;
  }

  const caPem = env.DB_SSL_CA_PEM?.trim();
  const caFile = env.DB_SSL_CA_FILE?.trim();

  if (caPem) {
    return { rejectUnauthorized: true, ca: validateCaPem(caPem, 'DB_SSL_CA_PEM') };
  }
  if (caFile) {
    return {
      rejectUnauthorized: true,
      ca: validateCaPem(fs.readFileSync(caFile, 'utf8'), 'DB_SSL_CA_FILE'),
    };
  }

  const inRailway = Boolean(env.RAILWAY_ENVIRONMENT || env.RAILWAY_PROJECT_ID);
  const isPrivateRailwayMesh = hostname.endsWith('.railway.internal');
  if (inRailway && isPrivateRailwayMesh && !STRICT_SSL_MODES.has(sslMode ?? '')) {
    return false;
  }

  return { rejectUnauthorized: true };
}

/**
 * Initializes and returns the typed Drizzle database client.
 *
 * Supports dual-mode execution:
 * 1. Standard PostgreSQL via `DATABASE_URL` (Railway production, Docker, RDS).
 * 2. Embedded PostgreSQL (`@electric-sql/pglite`) for local zero-config runs and testing.
 */
export async function getDb(): Promise<BibleDeskDb> {
  if (dbInstance) return dbInstance;

  const databaseUrl = process.env.DATABASE_URL;

  if (databaseUrl && !databaseUrl.startsWith('pglite://')) {
    // Standard PostgreSQL via pg.Pool
    const { Pool } = await import('pg');
    const { drizzle } = await import('drizzle-orm/node-postgres');

    const pool = new Pool({
      connectionString: databaseUrl,
      ssl: resolveDbSslConfig(databaseUrl),
    });
    dbInstance = drizzle(pool, { schema });

    // Auto-apply schema migrations if tables do not exist
    await ensureSchema({
      exec: async (sqlText: string) => {
        await pool.query(sqlText);
      },
    });

    return dbInstance;
  }

  // Embedded PostgreSQL via PGlite (Real Postgres compiled to WASM)
  const { PGlite } = await import('@electric-sql/pglite');
  const { drizzle } = await import('drizzle-orm/pglite');

  const dataDir = process.env.PGLITE_DATA_DIR || path.join(process.cwd(), 'data', 'bibledesk_pg');
  if (!fs.existsSync(/*turbopackIgnore: true*/ dataDir)) {
    fs.mkdirSync(/*turbopackIgnore: true*/ dataDir, { recursive: true });
  }

  const client = new PGlite(dataDir);
  dbInstance = drizzle(client, { schema });

  // Ensure tables exist in embedded mode
  await ensureSchema(client);

  return dbInstance;
}

/**
 * Auto-applies every migration in drizzle/*.sql if tables are missing.
 * Idempotent: "already exists" errors are skipped; all unexpected DDL errors
 * are logged and rethrown rather than silently swallowed.
 */
export async function ensureSchema(client: { exec: (sql: string) => Promise<unknown> }) {
  const drizzleDir = path.join(process.cwd(), 'drizzle');
  if (!fs.existsSync(drizzleDir)) return;
  const files = fs
    .readdirSync(drizzleDir)
    .filter((f) => f.endsWith('.sql'))
    .sort();
  for (const file of files) {
    const sqlText = fs.readFileSync(path.join(drizzleDir, file), 'utf8');
    const statements = sqlText.split('--> statement-breakpoint');
    for (const stmt of statements) {
      const trimmed = stmt.trim();
      if (!trimmed) continue;
      try {
        await client.exec(trimmed);
      } catch (e: unknown) {
        const message = e instanceof Error ? e.message : String(e);
        if (!message.toLowerCase().includes('already exists')) {
          console.error(`[DB] Schema migration failed in ${file}:`, message);
          throw e;
        }
      }
    }
  }
}

export * from './schema';
