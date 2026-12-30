import { NextRequest, NextResponse } from 'next/server';
import { TRANSLATIONS, type TranslationId } from '@/types';
import { getLocalBibleModule, searchLocalBible } from '@/lib/bible-local';
import { defineRoute, routeError, type RouteSchema } from '@/lib/platform';

export const runtime = 'nodejs';
export const dynamic = 'force-dynamic';

interface SearchInput {
  query: string;
  translation: TranslationId;
  hasQueryParam: boolean;
}

const searchSchema: RouteSchema<SearchInput> = {
  safeParse(input: unknown) {
    const params = (input ?? {}) as Record<string, unknown>;
    const rawQuery =
      typeof params.query === 'string' && params.query.length > 0
        ? params.query
        : typeof params.q === 'string'
        ? params.q
        : '';
    const hasQueryParam = 'query' in params || 'q' in params;
    const rawTranslation = params.translation;
    const translation = (
      typeof rawTranslation === 'string' && rawTranslation.trim()
        ? rawTranslation.trim().toLowerCase()
        : 'web'
    ) as TranslationId;
    const normalizedQuery = rawQuery.trim().replace(/^psalm(\s+\d)/i, 'Psalms$1');
    return { success: true, data: { query: normalizedQuery, translation, hasQueryParam } };
  },
};

export const GET = defineRoute({
  schema: searchSchema,
  handler: async (_req: NextRequest, { query, translation, hasQueryParam }, { requestId }) => {
    if (!hasQueryParam) {
      return routeError(
        requestId,
        400,
        'Missing required search parameter "query" (or alias "q").',
        'INVALID_QUERY'
      );
    }

    if (!query || query.trim().length < 2) {
      return routeError(
        requestId,
        400,
        'Search parameter "query" (or "q") must be at least 2 characters.',
        'INVALID_QUERY'
      );
    }

    if (!TRANSLATIONS.some((t) => t.id === translation)) {
      return routeError(
        requestId,
        400,
        `Invalid translation: "${translation}". Supported translations: ${TRANSLATIONS.map((t) => t.id).join(', ')}.`,
        'INVALID_TRANSLATION'
      );
    }

    const trimmed = query.trim();

    try {
      if (!getLocalBibleModule(translation)) {
        return routeError(requestId, 503, 'This edition is unavailable for text search.', 'EDITION_UNAVAILABLE');
      }
      const { results, total } = searchLocalBible(trimmed, translation, 30);
      return NextResponse.json({ success: true, query: trimmed, translation, results, total, source: 'local' });
    } catch (err: unknown) {
      console.error('[api/bible/search] Error:', err);
      return routeError(requestId, 500, 'Search failed.', 'SEARCH_FAILED');
    }
  },
});
