import { NextRequest, NextResponse } from 'next/server';
import { getDb, scriptureVerses, commentaries, studyNotes } from '@/db';
import { and, eq, ilike, or } from 'drizzle-orm';
import { getAuthenticatedUser } from '@/lib/auth';
import { isPublicTranslation } from '@/types';
import { getLocalPassage, parseReference, searchLocalBible } from '@/lib/bible-local';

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

/** Strips wrapping single/double quotation marks and normalizes common aliases like "Psalm" -> "Psalms". */
export function normalizeSearchQuery(raw: string): string {
  const unwrapped = raw
    .trim()
    .replace(/^["'“”‘’]+|["'“”‘’]+$/g, '')
    .replace(/\s+/g, ' ')
    .trim();
  return unwrapped.replace(/^psalm(\s+\d)/i, 'Psalms$1');
}

export async function GET(req: NextRequest) {
  const { searchParams } = new URL(req.url);
  const rawQ = searchParams.get('q')?.trim();
  const scope = searchParams.get('scope') || searchParams.get('type') || 'all'; // 'all' | 'scripture' | 'commentary' | 'notes'
  const limit = Math.min(50, Math.max(1, parseInt(searchParams.get('limit') || '20', 10) || 20));

  if (!rawQ) {
    return NextResponse.json(
      { error: 'Search query "q" is required' },
      { status: 400 }
    );
  }

  const q = normalizeSearchQuery(rawQ);
  if (!q) {
    return NextResponse.json(
      { error: 'Search query "q" is required' },
      { status: 400 }
    );
  }

  try {
    const db = await getDb();
    const pattern = `%${q}%`;

    const results: {
      scripture: any[];
      commentary: any[];
      notes: any[];
      totalCount: number;
    } = {
      scripture: [],
      commentary: [],
      notes: [],
      totalCount: 0,
    };

    // 1. Scripture search (reference lookup + DB + full 66-book bundled local module merge)
    if (scope === 'all' || scope === 'scripture') {
      const seenRefs = new Set<string>();
      const combinedScripture: any[] = [];

      // Direct reference lookup (e.g. "John 3:16", "Psalm 23:1", "1 John 4", "Song of Solomon 2")
      const parsedRef = parseReference(q);
      let skipFullTextVerseScan = false;
      if (parsedRef) {
        const normalizedBook = parsedRef.book.replace(/^psalm$/i, 'Psalms');
        const refString = parsedRef.startVerse !== undefined
          ? `${normalizedBook} ${parsedRef.chapter}:${parsedRef.startVerse}${parsedRef.endVerse && parsedRef.endVerse !== parsedRef.startVerse ? `-${parsedRef.endVerse}` : ''}`
          : `${normalizedBook} ${parsedRef.chapter}`;
        const directPassage = getLocalPassage(refString, 'web');
        if (directPassage?.verses?.length) {
          if (parsedRef.startVerse !== undefined) {
            skipFullTextVerseScan = true;
          }
          for (const v of directPassage.verses) {
            if (combinedScripture.length >= limit) break;
            const reference = `${v.book_name || normalizedBook} ${v.chapter}:${v.verse}`;
            if (seenRefs.has(reference)) continue;
            seenRefs.add(reference);
            combinedScripture.push({
              type: 'scripture',
              id: `ref_${v.book_name || normalizedBook}_${v.chapter}_${v.verse}`,
              reference,
              book: v.book_name || normalizedBook,
              chapter: v.chapter,
              verse: v.verse,
              text: v.text,
              translation: 'web',
            });
          }
        }
      }

      if (!skipFullTextVerseScan && combinedScripture.length < limit) {
        const verses = await db
          .select()
          .from(scriptureVerses)
          .where(ilike(scriptureVerses.text, pattern))
          .limit(limit);

        for (const v of verses) {
          if (!isPublicTranslation(v.translation)) continue;
          if (combinedScripture.length >= limit) break;
          const reference = `${v.book} ${v.chapter}:${v.verse}`;
          if (seenRefs.has(reference)) continue;
          seenRefs.add(reference);
          combinedScripture.push({
            type: 'scripture',
            id: v.id,
            reference,
            book: v.book,
            chapter: v.chapter,
            verse: v.verse,
            text: v.text,
            translation: v.translation,
          });
        }
      }

      if (!skipFullTextVerseScan && combinedScripture.length < limit) {
        const localSearch = searchLocalBible(q, 'web', limit);
        for (const item of localSearch.results) {
          if (combinedScripture.length >= limit) break;
          if (seenRefs.has(item.reference)) continue;
          seenRefs.add(item.reference);
          combinedScripture.push({
            type: 'scripture',
            id: `local_${item.book}_${item.chapter}_${item.verse}`,
            reference: item.reference,
            book: item.book,
            chapter: item.chapter,
            verse: item.verse,
            text: item.text,
            translation: 'web',
          });
        }
      }

      results.scripture = combinedScripture;
    }

    // 2. Commentary search
    if (scope === 'all' || scope === 'commentary') {
      const comms = await db
        .select()
        .from(commentaries)
        .where(
          or(
            ilike(commentaries.title, pattern),
            ilike(commentaries.summary, pattern),
            ilike(commentaries.verseRef, pattern)
          )
        )
        .limit(limit);

      results.commentary = comms.map((c: any) => ({
        type: 'commentary',
        id: c.id,
        verseRef: c.verseRef,
        title: c.title,
        summary: c.summary,
        confidence: c.confidence,
        confidenceScore: c.confidenceScore,
      }));
    }

    // 3. Notes search (strictly scoped to caller's userId so private notes never leak across users)
    if (scope === 'all' || scope === 'notes') {
      const authUser = await getAuthenticatedUser(req);
      if (!isCloudProductionGuest(Boolean(authUser))) {
        const ownerId = authUser?.id || DEFAULT_USER_ID;

        const notes = await db
          .select()
          .from(studyNotes)
          .where(
            and(
              eq(studyNotes.userId, ownerId),
              or(
                ilike(studyNotes.title, pattern),
                ilike(studyNotes.content, pattern),
                ilike(studyNotes.verseRef, pattern)
              )
            )
          )
          .limit(limit);

        results.notes = notes.map((n: any) => ({
          type: 'note',
          id: n.id,
          verseRef: n.verseRef,
          title: n.title,
          content: n.content,
          tags: n.tags,
          updatedAt: n.updatedAt,
        }));
      }
    }

    results.totalCount =
      results.scripture.length +
      results.commentary.length +
      results.notes.length;

    return NextResponse.json({
      success: true,
      query: q,
      scope,
      results,
    });
  } catch (err: unknown) {
    console.error('[API /search] Error:', err);
    return NextResponse.json(
      { error: 'Failed to execute search.' },
      { status: 500 }
    );
  }
}
