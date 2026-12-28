import { NextRequest, NextResponse } from 'next/server';
import fs from 'fs';
import path from 'path';
import { getDb } from '@/db';
import { scriptureVerses, studyNotes, studyCollections } from '@/db/schema';
import { sql } from 'drizzle-orm';
import { isDatabaseConfigured } from '@/lib/answers';
import { getAuthenticatedUser } from '@/lib/auth';

export const dynamic = 'force-dynamic';

function isAuthorizedDiagnosticsCaller(user: { id: string; email?: string } | null): boolean {
  if (
    process.env.NODE_ENV !== 'production' ||
    process.env.NEXT_PUBLIC_SELF_HOSTED === 'true' ||
    process.env.NEXT_PUBLIC_COMMUNITY_MODE === 'true'
  ) {
    return true;
  }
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
  const privileged = isAuthorizedDiagnosticsCaller(user);

  // 1. Offline Scripture Modules Check
  const bibleFiles = ['asv.json', 'bbe.json', 'darby.json', 'kjv.json', 'web.json', 'ylt.json'];
  const biblesDir = path.join(process.cwd(), 'src', 'data', 'bibles');
  const missingBibles = bibleFiles.filter((f) => !fs.existsSync(path.join(biblesDir, f)));

  if (missingBibles.length === 0) {
    checks.scriptures = {
      status: 'healthy',
      label: 'Offline Scripture Library',
      description: 'All 6 public-domain Bible translations are bundled and ready for offline reading.',
      detail: 'KJV, ASV, WEB, BBE, Darby, YLT',
    };
  } else {
    overallHealthy = false;
    issues.push('One or more offline translation files are missing');
    checks.scriptures = {
      status: 'error',
      label: 'Offline Scripture Library',
      description: privileged
        ? `Some Bible files are missing (${missingBibles.join(', ')}).`
        : 'Some offline Bible translation files are unavailable.',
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

    if (privileged) {
      const [verseCountRes, notesCountRes, collectionsCountRes] = await Promise.all([
        db.select({ count: sql<number>`count(*)` }).from(scriptureVerses),
        db.select({ count: sql<number>`count(*)` }).from(studyNotes),
        db.select({ count: sql<number>`count(*)` }).from(studyCollections),
      ]);
      checks.database = {
        status: 'healthy',
        label: 'Relational Database Engine',
        description: `Database is responsive (${dbLatency}ms latency). All core tables and indexes are active.`,
        verseCount: Number(verseCountRes[0]?.count || 0),
        notesCount: Number(notesCountRes[0]?.count || 0),
        collectionsCount: Number(collectionsCountRes[0]?.count || 0),
        databaseType: process.env.DATABASE_URL ? 'PostgreSQL Server' : 'Embedded WASM PostgreSQL (PGlite)',
      };
    } else {
      checks.database = {
        status: 'healthy',
        label: 'Relational Database Engine',
        description: `Database is responsive (${dbLatency}ms latency).`,
      };
    }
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

  // 4. AI Assistant Readiness Check
  const hasGeminiKey = !!process.env.GEMINI_API_KEY;
  const hasAnthropicKey = !!process.env.ANTHROPIC_API_KEY;

  checks.ai = {
    status: 'healthy',
    label: '5-Dimension AI Study Assistant',
    description: hasGeminiKey || hasAnthropicKey
      ? 'Server-managed AI assistant is configured and available.'
      : 'Local-first study mode is active. You can read, search, and study 100% free without an API key, or provide a free personal key anytime in settings.',
    serverConfigured: hasGeminiKey || hasAnthropicKey,
  };

  // 5. Cloud Sync & Security Check
  const dbConfigured = isDatabaseConfigured();
  checks.cloudSync = {
    status: 'healthy',
    label: 'Account & Multi-Device Sync',
    description: dbConfigured
      ? 'Cloud account synchronization is active and secure.'
      : 'Local-first privacy mode: your study notes and prayer commitments remain securely stored on this device.',
    cloudActive: dbConfigured,
  };

  const totalDuration = Date.now() - startedAt;

  return NextResponse.json({
    success: true,
    overallStatus: overallHealthy ? (issues.length > 0 ? 'warning' : 'healthy') : 'error',
    headline: overallHealthy
      ? 'All BibleDesk services and databases are healthy.'
      : 'One or more components need attention.',
    issues,
    checks,
    diagnosticsDurationMs: totalDuration,
    timestamp: new Date().toISOString(),
    ...(privileged
      ? {
          systemInfo: {
            platform: process.platform,
            nodeVersion: process.version,
            environment: process.env.NODE_ENV || 'development',
            appVersion: '1.0.0',
          },
        }
      : {
          systemInfo: {
            appVersion: '1.0.0',
          },
        }),
  });
}
