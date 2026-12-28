import path from 'path';
import fs from 'fs';
import type { NodePgDatabase } from 'drizzle-orm/node-postgres';
import type { PgliteDatabase } from 'drizzle-orm/pglite';
import * as schema from './schema';

/** Union of the two supported Drizzle backends (Railway PostgreSQL / embedded PGlite). */
export type BibleDeskDb = NodePgDatabase<typeof schema> | PgliteDatabase<typeof schema>;

let dbInstance: BibleDeskDb | null = null;

export type DbSslConfig = false | { rejectUnauthorized: boolean; ca?: string };

const LOCAL_DB_HOSTS = new Set(['localhost', '127.0.0.1', '::1', '[::1]']);

/**
 * Resolves TLS settings for a PostgreSQL connection URL.
 * - Disables SSL only for local loopback hosts or explicit `sslmode=disable`.
 * - Enforces certificate verification (`rejectUnauthorized: true`) for all remote hosts.
 * - Optionally loads a custom CA bundle via `DB_SSL_CA_PEM` or `DB_SSL_CA_FILE`.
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
    return { rejectUnauthorized: true, ca: caPem.replace(/\\n/g, '\n') };
  }
  if (caFile) {
    return { rejectUnauthorized: true, ca: fs.readFileSync(caFile, 'utf8') };
  }

  const inRailway = Boolean(env.RAILWAY_ENVIRONMENT || env.RAILWAY_PROJECT_ID);
  const isRailwayManagedHost =
    hostname.endsWith('.railway.internal') || hostname.endsWith('.rlwy.net');
  if (inRailway && isRailwayManagedHost) {
    return { rejectUnauthorized: false };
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
