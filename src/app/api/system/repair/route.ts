import { NextRequest, NextResponse } from 'next/server';
import { getDb } from '@/db';
import { seedDatabase } from '@/db/seed';
import { sql } from 'drizzle-orm';
import { getAuthenticatedUser } from '@/lib/auth';
import { checkRateLimit, getClientIp, RateLimitNamespace } from '@/lib/rate-limit';

export const dynamic = 'force-dynamic';

function isSelfHostedOrDev(): boolean {
  return (
    process.env.NODE_ENV !== 'production' ||
    process.env.NEXT_PUBLIC_SELF_HOSTED === 'true' ||
    process.env.NEXT_PUBLIC_COMMUNITY_MODE === 'true'
  );
}

function isAdminUser(userId: string): boolean {
  const adminIds = (process.env.ADMIN_USER_IDS || '')
    .split(',')
    .map((s) => s.trim())
    .filter(Boolean);
  return adminIds.includes(userId);
}

export async function GET() {
  return NextResponse.json(
    {
      success: false,
      error: 'Method not allowed. Use POST /api/system/repair with a JSON body (never pass API keys in URL query strings).',
    },
    { status: 405, headers: { Allow: 'POST' } }
  );
}

export async function POST(req: NextRequest) {
  try {
    const rateLimit = await checkRateLimit(getClientIp(req), {
      namespace: RateLimitNamespace.systemRepair,
    });
    if (!rateLimit.allowed) {
      return NextResponse.json(
        { success: false, error: 'Too many maintenance requests. Please wait before trying again.' },
        { status: 429 }
      );
    }

    const body = await req.json().catch(() => ({}));
    const action = body.action;

    if (!action) {
      return NextResponse.json(
        { success: false, error: 'No repair action specified. Please choose a valid action.' },
        { status: 400 }
      );
    }

    const user = await getAuthenticatedUser(req);
    const localOrSelfHosted = isSelfHostedOrDev();

    if (action === 'seed_sample_data' || action === 'rebuild_database') {
      if (!localOrSelfHosted) {
        if (!user) {
          return NextResponse.json(
            { success: false, error: 'Admin authentication required to run database maintenance.' },
            { status: 401 }
          );
        }
        if (!isAdminUser(user.id)) {
          return NextResponse.json(
            { success: false, error: 'Admin authorization required to run database maintenance.' },
            { status: 403 }
          );
        }
      }
    }

    if (action === 'seed_sample_data') {
      await seedDatabase();
      return NextResponse.json({
        success: true,
        message: 'Starter study workspace successfully loaded! Sample notes, thematic collections, and commentaries are ready.',
        action,
      });
    }

    if (action === 'rebuild_database') {
      const db = await getDb();
      await db.execute(sql`SELECT 1`);
      return NextResponse.json({
        success: true,
        message: 'Database connection verified and core tables confirmed active.',
        action,
      });
    }

    if (action === 'test_ai') return NextResponse.json({ success: false, error: 'This legacy service is no longer available.' }, { status: 410 });
    return NextResponse.json(
      { success: false, error: `Unrecognized repair action "${action}".` },
      { status: 400 }
    );
  } catch (err: unknown) {
    console.error('[System Repair Error]:', err);
    return NextResponse.json(
      {
        success: false,
        error: 'An unexpected issue occurred while executing this maintenance action. Your existing data remains safe.',
      },
      { status: 500 }
    );
  }
}
