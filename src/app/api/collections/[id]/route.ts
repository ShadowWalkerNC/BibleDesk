import { NextRequest, NextResponse } from 'next/server';
import { getDb, studyCollections, collectionItems } from '@/db';
import { and, eq } from 'drizzle-orm';
import { getAuthenticatedUser } from '@/lib/auth';

export const runtime = 'nodejs';
export const dynamic = 'force-dynamic';

const DEFAULT_USER_ID = 'user_demo_01';

function isCloudProductionGuest(hasAuthUser: boolean): boolean {
  return (
    !hasAuthUser &&
    process.env.NODE_ENV === 'production' &&
    Boolean(process.env.DATABASE_URL) &&
    process.env.NEXT_PUBLIC_SELF_HOSTED !== 'true' &&
    process.env.NEXT_PUBLIC_COMMUNITY_MODE !== 'true'
  );
}

export async function DELETE(
  req: NextRequest,
  context: { params: Promise<{ id: string }> }
) {
  try {
    const { id: rawId } = await context.params;
    const id = rawId?.trim();
    if (!id) {
      return NextResponse.json({ error: 'Collection ID is required.' }, { status: 400 });
    }

    const authUser = await getAuthenticatedUser(req);
    if (!authUser && isCloudProductionGuest(false)) {
      return NextResponse.json(
        { error: 'Sign in required to delete study collections.', localOnly: true },
        { status: 401 }
      );
    }

    const userId = authUser?.id || DEFAULT_USER_ID;
    const db = await getDb();

    const [existing] = await db
      .select({ id: studyCollections.id, userId: studyCollections.userId })
      .from(studyCollections)
      .where(eq(studyCollections.id, id))
      .limit(1);

    if (!existing) {
      return NextResponse.json({ error: 'Collection not found.' }, { status: 404 });
    }

    if (existing.userId !== userId) {
      return NextResponse.json({ error: 'Cross-user collection deletion denied.' }, { status: 403 });
    }

    await db.delete(collectionItems).where(eq(collectionItems.collectionId, id));
    await db
      .delete(studyCollections)
      .where(and(eq(studyCollections.id, id), eq(studyCollections.userId, userId)));

    return NextResponse.json({ success: true, deletedId: id });
  } catch (err: unknown) {
    console.error('[API /collections/[id] DELETE] Error:', err);
    return NextResponse.json({ error: 'Failed to delete collection.' }, { status: 500 });
  }
}
