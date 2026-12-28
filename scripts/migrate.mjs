#!/usr/bin/env node
/**
 * scripts/migrate.mjs — Standalone fail-fast SQL migration runner.
 * Applies all drizzle/*.sql migrations idempotently to DATABASE_URL (PostgreSQL)
 * or skips cleanly when running in embedded PGlite mode (initialized by getDb()).
 */
import fs from 'node:fs';
import path from 'node:path';
import pg from 'pg';

const LOCAL_HOSTS = new Set(['localhost', '127.0.0.1', '::1', '[::1]']);
const STRICT_SSL_MODES = new Set(['require', 'verify-ca', 'verify-full']);

function validateCaPem(pem, source) {
  const normalized = pem.replace(/\\n/g, '\n').trim();
  if (!normalized.includes('-----BEGIN CERTIFICATE-----')) {
    throw new Error(`[migrate] Invalid CA certificate PEM in ${source}.`);
  }
  return normalized;
}

function resolveSsl(databaseUrl) {
  const parsed = new URL(databaseUrl);
  const host = parsed.hostname.toLowerCase();
  const sslMode = parsed.searchParams.get('sslmode')?.toLowerCase();
  if (LOCAL_HOSTS.has(host) || sslMode === 'disable') return false;
  const caPem = process.env.DB_SSL_CA_PEM?.trim();
  const caFile = process.env.DB_SSL_CA_FILE?.trim();
  if (caPem) return { rejectUnauthorized: true, ca: validateCaPem(caPem, 'DB_SSL_CA_PEM') };
  if (caFile) {
    return {
      rejectUnauthorized: true,
      ca: validateCaPem(fs.readFileSync(caFile, 'utf8'), 'DB_SSL_CA_FILE'),
    };
  }
  const inRailway = Boolean(process.env.RAILWAY_ENVIRONMENT || process.env.RAILWAY_PROJECT_ID);
  const isPrivateRailwayMesh = host.endsWith('.railway.internal');
  if (inRailway && isPrivateRailwayMesh && !STRICT_SSL_MODES.has(sslMode ?? '')) {
    return false;
  }
  return { rejectUnauthorized: true };
}

async function main() {
  const databaseUrl = process.env.DATABASE_URL?.trim();
  if (!databaseUrl || databaseUrl.startsWith('pglite://')) {
    console.log('[migrate] Embedded PGlite mode (no external DATABASE_URL); schema initializes automatically.');
    return;
  }

  const drizzleDir = path.join(process.cwd(), 'drizzle');
  if (!fs.existsSync(drizzleDir)) {
    throw new Error(`[migrate] drizzle directory not found at ${drizzleDir}`);
  }

  const files = fs
    .readdirSync(drizzleDir)
    .filter((f) => f.endsWith('.sql'))
    .sort();

  const pool = new pg.Pool({
    connectionString: databaseUrl,
    ssl: resolveSsl(databaseUrl),
  });

  try {
    let appliedCount = 0;
    for (const file of files) {
      const sqlText = fs.readFileSync(path.join(drizzleDir, file), 'utf8');
      const statements = sqlText.split('--> statement-breakpoint');
      for (const stmt of statements) {
        const trimmed = stmt.trim();
        if (!trimmed) continue;
        try {
          await pool.query(trimmed);
          appliedCount++;
        } catch (err) {
          const message = err instanceof Error ? err.message : String(err);
          if (!message.toLowerCase().includes('already exists')) {
            throw new Error(`[migrate] Failed in ${file}: ${message}`);
          }
        }
      }
    }
    console.log(`[migrate] Migrations completed cleanly (${files.length} file(s), ${appliedCount} new statement(s)).`);
  } finally {
    await pool.end();
  }
}

main().catch((err) => {
  console.error(err instanceof Error ? err.message : err);
  process.exit(1);
});
