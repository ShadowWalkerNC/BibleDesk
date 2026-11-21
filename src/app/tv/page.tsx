import type { Metadata } from 'next';
import { getLocalChapter } from '@/lib/bible-local';
import { getBookChapters } from '@/lib/books';
import { parseTvDeepLink, resolveTranslation } from '@/lib/tv-position';
import { type BiblePassage } from '@/types';
import { votdRefFor } from '@/lib/votd';
import TvReader from './reader';

export const metadata: Metadata = {
  title: 'BibleDesk TV',
  description: 'Ten-foot Bible reading: browse books, read chapters, switch translations.',
};

interface TvSearchParams {
  book?: string;
  chapter?: string;
  verse?: string;
  translation?: string;
  view?: string;
}

/**
 * Server-rendered first paint (chapter text in the HTML, no spinner on cold
 * WebView start); the client reader takes over for navigation via the same
 * chapter API the /bible desk uses. No new endpoints.
 *
 * Deep links reuse the desk's shape (?book=John&chapter=3&verse=16); a
 * linked chapter opens straight into the reader with server-rendered text,
 * otherwise the books grid is the entry point. The verse is clamped to the
 * chapter only when local text is available — otherwise the client clamps
 * it against the fetched passage.
 */
export default async function TvPage({
  searchParams,
}: {
  searchParams: Promise<TvSearchParams>;
}) {
  const params = await searchParams;
  const deep = parseTvDeepLink(params);
  const book = deep?.book ?? 'John';
  const chapter = deep?.chapter ?? 3;
  const translation = resolveTranslation(params.translation);
  const maxChapters = getBookChapters(book);
  const initial: BiblePassage | null = getLocalChapter(book, chapter, translation);
  const maxVerse = initial ? Math.max(...initial.verses.map((v) => v.verse)) : null;
  const verseTarget = deep ? (maxVerse === null ? deep.verse : Math.min(deep.verse, maxVerse)) : null;
  const initialView = params.view === 'chapters' ? 'chapters' : deep ? 'read' : 'books';
  const votdRef = votdRefFor();
  const votdChapter = getLocalChapter(votdRef.book, votdRef.chapter, translation);
  const initialVotdText = votdChapter?.verses.find((v) => v.verse === votdRef.verse)?.text ?? null;

  return (
    <TvReader
      initialBook={book}
      initialChapter={chapter}
      initialVerse={verseTarget ?? 1}
      initialVerseTarget={verseTarget}
      initialTranslation={translation}
      initialPassage={initial}
      initialView={initialView}
      initialMaxChapters={maxChapters}
      initialVotdRef={votdRef}
      initialVotdText={initialVotdText}
    />
  );
}
