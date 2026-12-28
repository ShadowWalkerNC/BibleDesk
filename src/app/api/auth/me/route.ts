// BibleDesk — GET/POST /api/auth/me
// Validates the Bearer JWT and returns/updates user profile + BYOK settings.

import { NextRequest, NextResponse } from 'next/server';
import { getDb } from '@/db';
import { profiles, users } from '@/db/schema';
import { eq } from 'drizzle-orm';
import { getAuthenticatedUser } from '@/lib/auth';
import { encryptByokKey, decryptByokKey } from '@/lib/byok-crypto';
import { isValidByokGeminiKey, isValidByokMuseKey } from '@/lib/gemini';
import { getUserTier } from '@/lib/tiers';

export const runtime = 'nodejs';
export const dynamic = 'force-dynamic';

export async function GET(req: NextRequest) {
  const user = await getAuthenticatedUser(req);
  if (!user) {
    return NextResponse.json(
      { success: false, error: 'Authentication required.' },
      { status: 401 }
    );
  }

  try {
    const db = await getDb();
    const [userRow] = await db
      .select({ id: users.id, email: users.email, name: users.name })
      .from(users)
      .where(eq(users.id, user.id))
      .limit(1);

    if (!userRow) {
      return NextResponse.json(
        { success: false, error: 'Account no longer exists.' },
        { status: 401 }
      );
    }

    const [profile] = await db
      .select({
        subscriptionTier: profiles.subscriptionTier,
        subscriptionStatus: profiles.subscriptionStatus,
        byokGeminiKey: profiles.byokGeminiKey,
        byokMuseKey: profiles.byokMuseKey,
      })
      .from(profiles)
      .where(eq(profiles.id, user.id))
      .limit(1);

    return NextResponse.json(
      {
        success: true,
        user: userRow,
        tier: getUserTier(profile ?? null),
        hasByokGemini: Boolean(decryptByokKey(profile?.byokGeminiKey)),
        hasByokMuse: Boolean(decryptByokKey(profile?.byokMuseKey)),
      },
      { headers: { 'Cache-Control': 'private, no-store' } }
    );
  } catch (err) {
    console.error('[api/auth/me] Error:', err);
    return NextResponse.json(
      { success: false, error: 'Unable to load account.' },
      { status: 500 }
    );
  }
}

export async function POST(req: NextRequest) {
  const user = await getAuthenticatedUser(req);
  if (!user) {
    return NextResponse.json({ success: false, error: 'Authentication required.' }, { status: 401 });
  }

  try {
    const body = await req.json().catch(() => ({}));
    const { geminiKey, museKey } = body;

    const db = await getDb();
    const updateData: Record<string, unknown> = { updatedAt: new Date() };

    if (geminiKey !== undefined) {
      const trimmed = typeof geminiKey === 'string' ? geminiKey.trim() : '';
      if (trimmed && !isValidByokGeminiKey(trimmed)) {
        return NextResponse.json(
          { success: false, error: 'Invalid Gemini API key format. Expected a key starting with "AIza".' },
          { status: 400 }
        );
      }
      updateData.byokGeminiKey = trimmed ? encryptByokKey(trimmed) : null;
    }

    if (museKey !== undefined) {
      const trimmed = typeof museKey === 'string' ? museKey.trim() : '';
      if (trimmed && !isValidByokMuseKey(trimmed)) {
        return NextResponse.json(
          { success: false, error: 'Invalid Muse AI key format. Expected a token starting with "muse_" or a valid Gemini key.' },
          { status: 400 }
        );
      }
      updateData.byokMuseKey = trimmed ? encryptByokKey(trimmed) : null;
    }

    await db.update(profiles).set(updateData).where(eq(profiles.id, user.id));

    const [updatedProfile] = await db
      .select({
        byokGeminiKey: profiles.byokGeminiKey,
        byokMuseKey: profiles.byokMuseKey,
      })
      .from(profiles)
      .where(eq(profiles.id, user.id))
      .limit(1);

    return NextResponse.json({
      success: true,
      message: 'AI preferences and keys saved successfully.',
      hasByokGemini: Boolean(decryptByokKey(updatedProfile?.byokGeminiKey)),
      hasByokMuse: Boolean(decryptByokKey(updatedProfile?.byokMuseKey)),
    });
  } catch (err) {
    console.error('[api/auth/me POST] Error:', err);
    return NextResponse.json({ success: false, error: 'Unable to save keys.' }, { status: 500 });
  }
}
