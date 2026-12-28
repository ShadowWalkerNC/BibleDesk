import { NextRequest, NextResponse } from 'next/server';
import { getDb, studyNotes, users } from '@/db';
import { and, eq, desc } from 'drizzle-orm';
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
        { error: 'Authentication required to access user study notes' },
        { status: 403 }
      ),
    };
  }

  if (isCloudProductionGuest(false)) {
    if (isWrite) {
      return {
        error: NextResponse.json(
          { error: 'Sign in required to sync study notes to cloud', localOnly: true },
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
        total: 0,
        notes: [],
        localOnly: true,
      });
    }
    const { userId } = resolved;

    const verseRef = (searchParams.get('verseRef') || searchParams.get('reference'))?.trim() || null;

    const db = await getDb();
    const notes = await db
      .select()
      .from(studyNotes)
      .where(
        verseRef
          ? and(eq(studyNotes.userId, userId), eq(studyNotes.verseRef, verseRef))
          : eq(studyNotes.userId, userId)
      )
      .orderBy(desc(studyNotes.updatedAt));

    return NextResponse.json({
      success: true,
      total: notes.length,
      notes,
    });
  } catch (err: unknown) {
    console.error('[API /notes GET] Error:', err);
    return NextResponse.json(
      { error: 'Failed to retrieve study notes.' },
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
    const resolved = await resolveOwnerId(req, body.userId, true);
    if ('error' in resolved) return resolved.error;
    const { userId } = resolved;

    const verseRef = (body.verseRef || body.reference || 'General').trim();
    const title = body.title?.trim() || (verseRef !== 'General' ? `${verseRef} Study Note` : 'Untitled Note');
    const content = body.content?.trim() || '';
    const tags = Array.isArray(body.tags) ? body.tags : [];

    if (!content && !body.title?.trim()) {
      return NextResponse.json(
        { error: 'Note title or content is required' },
        { status: 400 }
      );
    }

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

    let noteId = body.id || '';

    if (body.id) {
      const [existing] = await db
        .select({ userId: studyNotes.userId })
        .from(studyNotes)
        .where(eq(studyNotes.id, noteId))
        .limit(1);

      if (existing && existing.userId !== userId) {
        return NextResponse.json(
          { error: 'Cross-user note modification denied' },
          { status: 403 }
        );
      }
    } else if (verseRef !== 'General' && verseRef !== 'Research' && body.upsertByVerse !== false) {
      // Reuse existing note ID for this (userId, verseRef) so typing/updating a verse note
      // updates the canonical note instead of creating duplicate rows.
      const [existingForVerse] = await db
        .select({ id: studyNotes.id })
        .from(studyNotes)
        .where(and(eq(studyNotes.userId, userId), eq(studyNotes.verseRef, verseRef)))
        .limit(1);
      if (existingForVerse) {
        noteId = existingForVerse.id;
      }
    }

    if (!noteId) {
      noteId = `note_${uuidv4().slice(0, 8)}`;
    }

    const now = new Date();

    const [saved] = await db
      .insert(studyNotes)
      .values({
        id: noteId,
        userId,
        verseRef,
        title,
        content,
        tags,
        createdAt: now,
        updatedAt: now,
      })
      .onConflictDoUpdate({
        target: studyNotes.id,
        set: {
          verseRef,
          title,
          content,
          tags,
          updatedAt: now,
        },
      })
      .returning();

    return NextResponse.json({
      success: true,
      note: saved,
    });
  } catch (err: unknown) {
    console.error('[API /notes POST] Error:', err);
    return NextResponse.json(
      { error: 'Failed to save study note.' },
      { status: 500 }
    );
  }
}

export async function DELETE(req: NextRequest) {
  try {
    const { searchParams } = new URL(req.url);
    const id = searchParams.get('id')?.trim();
    const verseRef = (searchParams.get('verseRef') || searchParams.get('reference'))?.trim();

    if (!id && !verseRef) {
      return NextResponse.json(
        { error: 'Note ID or verseRef is required for deletion' },
        { status: 400 }
      );
    }

    const resolved = await resolveOwnerId(req, searchParams.get('userId'), true);
    if ('error' in resolved) return resolved.error;
    const { userId } = resolved;

    const db = await getDb();
    if (id) {
      const [existing] = await db
        .select({ userId: studyNotes.userId })
        .from(studyNotes)
        .where(eq(studyNotes.id, id))
        .limit(1);

      if (existing && existing.userId !== userId) {
        return NextResponse.json(
          { error: 'Cross-user note deletion denied' },
          { status: 403 }
        );
      }

      await db
        .delete(studyNotes)
        .where(and(eq(studyNotes.id, id), eq(studyNotes.userId, userId)));

      return NextResponse.json({
        success: true,
        deletedId: id,
      });
    }

    await db
      .delete(studyNotes)
      .where(and(eq(studyNotes.verseRef, verseRef!), eq(studyNotes.userId, userId)));

    return NextResponse.json({
      success: true,
      deletedVerseRef: verseRef,
    });
  } catch (err: unknown) {
    console.error('[API /notes DELETE] Error:', err);
    return NextResponse.json(
      { error: 'Failed to delete study note.' },
      { status: 500 }
    );
  }
}
