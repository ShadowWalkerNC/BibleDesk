import { NextRequest, NextResponse } from 'next/server';
import { getDb, studyCollections, collectionItems, users } from '@/db';
import { eq, desc, sql } from 'drizzle-orm';
import { getAuthenticatedUser } from '@/lib/auth';
import { v4 as uuidv4 } from 'uuid';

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

async function resolveOwnerId(
  req: NextRequest,
  requestedUserId?: string | null,
  isWrite = false
): Promise<{ userId: string; localOnly?: boolean } | { error: NextResponse }> {
  const authUser = await getAuthenticatedUser(req);
  const trimmedReq = requestedUserId?.trim();

  if (authUser) {
    if (trimmedReq && trimmedReq !== authUser.id) {
      return {
        error: NextResponse.json(
          { error: 'Cross-user access denied' },
          { status: 403 }
        ),
      };
    }
    return { userId: authUser.id };
  }

  if (trimmedReq && trimmedReq !== DEFAULT_USER_ID) {
    return {
      error: NextResponse.json(
        { error: 'Authentication required to access user collections' },
        { status: 403 }
      ),
    };
  }

  if (isCloudProductionGuest(false)) {
    if (isWrite) {
      return {
        error: NextResponse.json(
          { error: 'Sign in required to sync study collections to cloud', localOnly: true },
          { status: 401 }
        ),
      };
    }
    return { userId: '', localOnly: true };
  }

  return { userId: DEFAULT_USER_ID };
}

export async function GET(req: NextRequest) {
  try {
    const { searchParams } = new URL(req.url);
    const resolved = await resolveOwnerId(req, searchParams.get('userId'), false);
    if ('error' in resolved) return resolved.error;
    if (resolved.localOnly) {
      return NextResponse.json({
        success: true,
        collections: [],
        localOnly: true,
      });
    }
    const { userId } = resolved;

    const collectionId = searchParams.get('id');

    const db = await getDb();

    if (collectionId) {
      const [coll] = await db
        .select()
        .from(studyCollections)
        .where(eq(studyCollections.id, collectionId));

      if (!coll) {
        return NextResponse.json({ error: 'Collection not found' }, { status: 404 });
      }

      if (coll.userId !== userId) {
        return NextResponse.json({ error: 'Cross-user collection access denied' }, { status: 403 });
      }

      const items = await db
        .select()
        .from(collectionItems)
        .where(eq(collectionItems.collectionId, collectionId))
        .orderBy(desc(collectionItems.createdAt));

      return NextResponse.json({
        success: true,
        collection: coll,
        items,
      });
    }

    const colls = await db
      .select()
      .from(studyCollections)
      .where(eq(studyCollections.userId, userId))
      .orderBy(desc(studyCollections.createdAt));

    // Fetch item counts in a single grouped query instead of N+1 selects
    const counts = await db
      .select({
        collectionId: collectionItems.collectionId,
        count: sql<number>`count(*)`,
      })
      .from(collectionItems)
      .groupBy(collectionItems.collectionId);

    const countByColl = new Map(
      counts.map((row) => [row.collectionId, Number(row.count || 0)])
    );

    const result = colls.map((c) => ({
      ...c,
      itemCount: countByColl.get(c.id) ?? 0,
    }));

    return NextResponse.json({
      success: true,
      collections: result,
    });
  } catch (err: unknown) {
    console.error('[API /collections GET] Error:', err);
    return NextResponse.json(
      { error: 'Failed to retrieve collections.' },
      { status: 500 }
    );
  }
}

export async function POST(req: NextRequest) {
  try {
    let body: Record<string, any>;
    try {
      body = await req.json();
    } catch {
      return NextResponse.json(
        { error: 'Invalid JSON request body' },
        { status: 400 }
      );
    }
    if (!body || typeof body !== 'object' || Array.isArray(body)) {
      return NextResponse.json(
        { error: 'Invalid JSON request body' },
        { status: 400 }
      );
    }
    const action = body.action || 'create_collection'; // 'create_collection' | 'add_item'
    const resolved = await resolveOwnerId(req, body.userId, true);
    if ('error' in resolved) return resolved.error;
    const { userId } = resolved;

    const db = await getDb();

    // Ensure user exists
    await db
      .insert(users)
      .values({
        id: userId,
        email: `${userId}@bibledesk.local`,
        name: 'BibleDesk Scholar',
      })
      .onConflictDoNothing();

    if (action === 'add_item') {
      const { collectionId, itemType, itemRef, notes } = body;
      if (!collectionId || !itemType || !itemRef) {
        return NextResponse.json(
          { error: 'collectionId, itemType, and itemRef are required to add an item' },
          { status: 400 }
        );
      }

      const [coll] = await db
        .select({ userId: studyCollections.userId })
        .from(studyCollections)
        .where(eq(studyCollections.id, collectionId))
        .limit(1);

      if (!coll) {
        return NextResponse.json({ error: 'Collection not found' }, { status: 404 });
      }
      if (coll.userId !== userId) {
        return NextResponse.json({ error: 'Cross-user collection modification denied' }, { status: 403 });
      }

      const itemId = `ci_${uuidv4().slice(0, 8)}`;
      const [item] = await db
        .insert(collectionItems)
        .values({
          id: itemId,
          collectionId,
          itemType,
          itemRef,
          notes: notes || null,
        })
        .returning();

      return NextResponse.json({
        success: true,
        item,
      });
    }

    // Default: create a new collection
    const name = body.name?.trim();
    if (!name) {
      return NextResponse.json(
        { error: 'Collection name is required' },
        { status: 400 }
      );
    }

    const collId = body.id || `coll_${uuidv4().slice(0, 8)}`;
    const [created] = await db
      .insert(studyCollections)
      .values({
        id: collId,
        userId,
        name,
        description: body.description?.trim() || null,
        color: body.color || '#b58414',
      })
      .returning();

    return NextResponse.json({
      success: true,
      collection: created,
    });
  } catch (err: unknown) {
    console.error('[API /collections POST] Error:', err);
    return NextResponse.json(
      { error: 'Failed to save collection.' },
      { status: 500 }
    );
  }
}
