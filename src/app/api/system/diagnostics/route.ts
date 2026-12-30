import { NextRequest, NextResponse } from 'next/server';
import fs from 'fs';
import path from 'path';
import { getDb } from '@/db';
import { TRANSLATIONS } from '@/types';
import { scriptureVerses, studyNotes, studyCollections } from '@/db/schema';
import { sql } from 'drizzle-orm';
import webPackage from '../../../../../package.json';
import { getAuthenticatedUser } from '@/lib/auth';

export const dynamic = 'force-dynamic';

function isAuthorizedDiagnosticsCaller(user: { id: string; email?: string } | null): boolean {
  if (!user) return false;
  const adminIds = (process.env.ADMIN_USER_IDS || '')
    .split(',')
    .map((s) => s.trim())
    .filter(Boolean);
  return adminIds.includes(user.id);
}

export async function GET(req: NextRequest) {
  const startedAt = Date.now();
  const checks: Record<string, any> = {};
  let overallHealthy = true;
  const issues: string[] = [];
  const user = await getAuthenticatedUser(req);
  if (!isAuthorizedDiagnosticsCaller(user)) {
    return NextResponse.json({ success: false, error: 'Administrator access required.' },
      { status: user ? 403 : 401, headers: { 'Cache-Control': 'no-store' } });
  }

  // 1. Offline Scripture Modules Check
  const bibleFiles = TRANSLATIONS.map(t => `${t.id}.json`);
  const biblesDir = path.join(process.cwd(), 'src', 'data', 'bibles');
  const missingBibles = bibleFiles.filter((f) => !fs.existsSync(path.join(biblesDir, f)));

  if (missingBibles.length === 0) {
    checks.scriptures = {
      status: 'healthy',
      label: 'Offline Scripture Library',
      description: 'All public reader editions are present on this server.',
      detail: TRANSLATIONS.map(t => t.id.toUpperCase()).join(', '),
    };
  } else {
    overallHealthy = false;
    issues.push('One or more offline translation files are missing');
    checks.scriptures = {
      status: 'error',
      label: 'Offline Scripture Library',
      description: `Some Bible files are missing (${missingBibles.join(', ')}).`,
      action: 'Restore the bundled public-domain translation modules.',
    };
  }

  // 2. Strong's Lexicon & TSK Cross-References Check
  const lexiconDir = path.join(process.cwd(), 'src', 'data', 'lexicon');
  const greekOk = fs.existsSync(path.join(lexiconDir, 'greek.json'));
  const hebrewOk = fs.existsSync(path.join(lexiconDir, 'hebrew.json'));
  const tskOk = fs.existsSync(path.join(lexiconDir, 'cross_references.json'));

  if (greekOk && hebrewOk && tskOk) {
    checks.lexicons = {
      status: 'healthy',
      label: 'Original Language Dictionaries & Cross-References',
      description: "Strong's Greek (5.5k), Hebrew (8.6k), and Treasury of Scripture Knowledge cross-references are ready.",
    };
  } else {
    checks.lexicons = {
      status: 'warning',
      label: 'Original Language Dictionaries',
      description: 'One or more original language index files are missing. Lexical lookups may be limited.',
    };
  }

  // 3. Database Layer Check (read-only — never auto-seeds on GET)
  const dbStart = Date.now();
  try {
    const db = await getDb();
    await db.execute(sql`SELECT 1`);
    const dbLatency = Date.now() - dbStart;

    const [verseCountRes, notesCountRes, collectionsCountRes] = await Promise.all([
      db.select({ count: sql<number>`count(*)` }).from(scriptureVerses),
      db.select({ count: sql<number>`count(*)` }).from(studyNotes),
      db.select({ count: sql<number>`count(*)` }).from(studyCollections),
    ]);
    checks.database = {
      status: 'healthy',
      label: 'Relational Database Engine',
      description: `Database is responsive (${dbLatency}ms latency). Selected tables responded.`,
      verseCount: Number(verseCountRes[0]?.count || 0),
      notesCount: Number(notesCountRes[0]?.count || 0),
      collectionsCount: Number(collectionsCountRes[0]?.count || 0),
      databaseType: process.env.DATABASE_URL ? 'PostgreSQL Server' : 'Embedded WASM PostgreSQL (PGlite)',
    };
  } catch (err: unknown) {
    overallHealthy = false;
    issues.push('Database connection error');
    console.error('[Diagnostics] DB check failed:', err);
    checks.database = {
      status: 'error',
      label: 'Relational Database Engine',
      description: 'Could not connect to the database. Storage and search functions may be unavailable.',
      action: 'Verify DATABASE_URL configuration and database availability.',
    };
  }

  checks.cloudSync = {
    status: 'unavailable',
    label: 'Desktop sync',
    description: 'Desktop libraries do not sync with the web service.',
    cloudActive: false,
  };

  const totalDuration = Date.now() - startedAt;

  return NextResponse.json({
    success: true,
    overallStatus: overallHealthy ? (issues.length > 0 ? 'warning' : 'healthy') : 'error',
    headline: overallHealthy && issues.length === 0
      ? 'The selected service checks passed.'
      : 'One or more components need attention.',
    issues,
    checks,
    diagnosticsDurationMs: totalDuration,
    timestamp: new Date().toISOString(),
    systemInfo: {
      platform: process.platform,
      nodeVersion: process.version,
      environment: process.env.NODE_ENV || 'development',
      appVersion: webPackage.version,
    },
  }, { headers: { 'Cache-Control': 'no-store' } });
}
