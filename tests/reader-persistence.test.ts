import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { getUserTier } from '../src/lib/tiers';
import { BIBLE_BOOKS, getBookChapters } from '../src/lib/books';
import { TRANSLATIONS, type TranslationId } from '../src/types';
import { POST as checkoutPost } from '../src/app/api/billing/checkout/route';
import { POST as portalPost } from '../src/app/api/billing/portal/route';

function normalizeHighlightMap(raw: Record<string, string>): Record<string, string> {
  const validColors = new Set(['yellow', 'green', 'blue', 'red']);
  const out: Record<string, string> = {};
  for (const [k, color] of Object.entries(raw)) {
    if (!validColors.has(color)) continue;
    const canon = k.match(/^(.+?):(\d+):(\d+)$/);
    const legacy = !canon ? k.match(/^(.+?)-(\d+)-(\d+)$/) : null;
    const match = canon || legacy;
    if (!match) continue;
    const book = match[1].trim().replace(/^psalm$/i, 'Psalms');
    out[`${book}:${match[2]}:${match[3]}`] = color;
  }
  return out;
}

test('highlight key migration normalizes legacy hyphen keys and Psalm alias', () => {
  const migrated = normalizeHighlightMap({
    'John-3-16': 'yellow',
    'Psalm-23-1': 'blue',
    'Romans:8:28': 'green',
    'bad-key': 'purple',
  });
  assert.deepEqual(migrated, {
    'John:3:16': 'yellow',
    'Psalms:23:1': 'blue',
    'Romans:8:28': 'green',
  });
});

test('getUserTier returns free when paid billing is unconfigured even in self-hosted mode', () => {
  const prevStripe = process.env.STRIPE_SECRET_KEY;
  const prevSelf = process.env.NEXT_PUBLIC_SELF_HOSTED;
  delete process.env.STRIPE_SECRET_KEY;
  process.env.NEXT_PUBLIC_SELF_HOSTED = 'true';
  try {
    assert.equal(getUserTier({ subscriptionTier: 'pro', subscriptionStatus: 'active' }), 'free');
    assert.equal(getUserTier(null), 'free');
  } finally {
    if (prevStripe === undefined) delete process.env.STRIPE_SECRET_KEY;
    else process.env.STRIPE_SECRET_KEY = prevStripe;
    if (prevSelf === undefined) delete process.env.NEXT_PUBLIC_SELF_HOSTED;
    else process.env.NEXT_PUBLIC_SELF_HOSTED = prevSelf;
  }
});

test('billing checkout and portal return 410 Gone in free+BYOK mode', async () => {
  const cRes = await checkoutPost();
  assert.equal(cRes.status, 410);
  const cBody = await cRes.json();
  assert.equal(cBody.success, false);

  const pRes = await portalPost();
  assert.equal(pRes.status, 410);
  const pBody = await pRes.json();
  assert.equal(pBody.success, false);
});

function normalizeCanonicalBook(rawBook: string): string | null {
  const trimmed = rawBook.trim().replace(/^psalm$/i, 'Psalms');
  const match = BIBLE_BOOKS.find((b) => b.name.toLowerCase() === trimmed.toLowerCase());
  return match ? match.name : null;
}

function normalizeNoteStorageTarget(verseRef: string): string {
  const trimmed = verseRef.trim();
  const refMatch = trimmed.match(/^((?:[1-3]\s+)?[A-Za-z\s]+?)\s+(\d+):(\d+)$/);
  if (refMatch) {
    const canonicalBook = normalizeCanonicalBook(refMatch[1]) ?? refMatch[1].trim().replace(/^psalm$/i, 'Psalms');
    return `${canonicalBook}:${refMatch[2]}:${refMatch[3]}`;
  }
  return trimmed.replace(/^psalm(?=\s|$)/i, 'Psalms');
}

test('canonical book normalization maps Psalm -> Psalms and fixes casing across all 66 books', () => {
  assert.equal(normalizeCanonicalBook('Psalm'), 'Psalms');
  assert.equal(normalizeCanonicalBook('psalm'), 'Psalms');
  assert.equal(normalizeCanonicalBook('Psalms'), 'Psalms');
  assert.equal(normalizeCanonicalBook('john'), 'John');
  assert.equal(normalizeCanonicalBook('1 corinthians'), '1 Corinthians');
  assert.equal(normalizeCanonicalBook('song of solomon'), 'Song of Solomon');
  assert.equal(normalizeCanonicalBook('NotABook'), null);

  for (const book of BIBLE_BOOKS) {
    assert.equal(normalizeCanonicalBook(book.name.toLowerCase()), book.name);
  }
});

test('ResearchAssistant biblenote target normalization aligns Psalm and lowercase book names', () => {
  assert.equal(normalizeNoteStorageTarget('Psalm 23:1'), 'Psalms:23:1');
  assert.equal(normalizeNoteStorageTarget('john 3:16'), 'John:3:16');
  assert.equal(normalizeNoteStorageTarget('1 corinthians 13:4'), '1 Corinthians:13:4');
});

const VALID_TRANSLATION_IDS = new Set<string>(TRANSLATIONS.map((t) => t.id));

function parseLastReadPosition(raw: string | null): {
  book?: string;
  chapter?: number;
  translation?: TranslationId;
} | null {
  if (!raw) return null;
  try {
    const parsed = JSON.parse(raw) as Record<string, unknown>;
    if (!parsed || typeof parsed !== 'object') return null;
    const result: { book?: string; chapter?: number; translation?: TranslationId } = {};
    if (typeof parsed.book === 'string' && parsed.book.trim()) {
      const canonicalBook = normalizeCanonicalBook(parsed.book);
      if (canonicalBook) result.book = canonicalBook;
    }
    const chapterNum = Number(parsed.chapter);
    if (Number.isInteger(chapterNum) && chapterNum >= 1) {
      const targetBook = result.book ?? 'John';
      if (chapterNum <= getBookChapters(targetBook)) {
        result.chapter = chapterNum;
      }
    }
    if (typeof parsed.translation === 'string') {
      const normalized = parsed.translation.trim().toLowerCase();
      if (VALID_TRANSLATION_IDS.has(normalized)) {
        result.translation = normalized as TranslationId;
      }
    }
    return result;
  } catch {
    return null;
  }
}

test('bibledesk_last_read_position parsing preserves kjv and normalizes book/chapter/translation', () => {
  const saved = parseLastReadPosition(
    JSON.stringify({ book: 'psalm', chapter: 23, translation: 'KJV' }),
  );
  assert.deepEqual(saved, {
    book: 'Psalms',
    chapter: 23,
    translation: 'kjv',
  });

  const invalid = parseLastReadPosition(
    JSON.stringify({ book: 'Obadiah', chapter: 99, translation: 'unknown' }),
  );
  assert.deepEqual(invalid, { book: 'Obadiah' });

  assert.equal(parseLastReadPosition('{bad json'), null);
  assert.equal(parseLastReadPosition(null), null);
});

test('reader persistence uses React state gate (isPosHydrated) so initial mount/StrictMode never clobbers saved kjv', () => {
  const readerPath = path.join(process.cwd(), 'src/app/bible/page.tsx');
  const source = fs.readFileSync(readerPath, 'utf8');

  assert.equal(source.includes('hasHydratedPosRef'), false, 'synchronous ref gate must be removed');
  assert.match(source, /const \[isPosHydrated,\s*setIsPosHydrated\]\s*=\s*useState\(false\);/);
  assert.match(source, /setIsPosHydrated\(true\);/);
  assert.match(
    source,
    /useEffect\(\(\)\s*=>\s*\{\s*if\s*\(!isPosHydrated\)\s*return;[\s\S]*?bibledesk_last_read_position[\s\S]*?\},\s*\[isPosHydrated,\s*selectedBook,\s*selectedChapter,\s*selectedTranslation\]\)/,
  );

  // Simulate React StrictMode mount commit sequence:
  // Commit 1 (initial render): translation='web', isPosHydrated=false
  // Hydration effect reads 'kjv' and queues state updates (translation='kjv', isPosHydrated=true).
  // Persistence effect on Commit 1 sees isPosHydrated=false -> skips write.
  // StrictMode re-runs effects on Commit 1 -> storage still holds 'kjv'.
  // Commit 2: translation='kjv', isPosHydrated=true -> persistence effect writes 'kjv'.
  let storageValue = JSON.stringify({ book: 'Romans', chapter: 8, translation: 'kjv' });
  let committedState = { book: 'John', chapter: 3, translation: 'web' as TranslationId, isPosHydrated: false };
  const queuedState = { ...committedState };

  const runHydrationEffect = () => {
    const parsed = parseLastReadPosition(storageValue);
    if (parsed?.book) queuedState.book = parsed.book;
    if (parsed?.chapter) queuedState.chapter = parsed.chapter;
    if (parsed?.translation) queuedState.translation = parsed.translation;
    queuedState.isPosHydrated = true;
  };
  const runPersistenceEffect = () => {
    if (!committedState.isPosHydrated) return;
    storageValue = JSON.stringify({
      book: committedState.book,
      chapter: committedState.chapter,
      translation: committedState.translation,
    });
  };

  // Mount commit + StrictMode double-effect before state commit
  runHydrationEffect();
  runPersistenceEffect();
  runHydrationEffect();
  runPersistenceEffect();
  assert.equal(JSON.parse(storageValue).translation, 'kjv');

  // Second commit after batched state update
  committedState = { ...queuedState };
  runPersistenceEffect();
  assert.deepEqual(JSON.parse(storageValue), {
    book: 'Romans',
    chapter: 8,
    translation: 'kjv',
  });
});

test('verse hover .rowActions CSS stays constrained inside .verseRow and .textPanel in 3-column layout', () => {
  const cssPath = path.join(process.cwd(), 'src/app/bible/page.module.css');
  const css = fs.readFileSync(cssPath, 'utf8');

  const textPanelMatch = css.match(/\.textPanel\s*\{([^}]+)\}/);
  assert.ok(textPanelMatch, '.textPanel rule should exist');
  assert.match(textPanelMatch[1], /min-width:\s*0;/);

  const rowActionsMatch = css.match(/^\.rowActions\s*\{([^}]+)\}/m);
  assert.ok(rowActionsMatch, '.rowActions rule should exist');
  const rowActionsBlock = rowActionsMatch[1];

  assert.match(rowActionsBlock, /right:\s*0\.5rem;/);
  assert.match(rowActionsBlock, /max-width:\s*calc\(100%\s*-\s*1rem\);/);
  assert.match(rowActionsBlock, /flex-wrap:\s*wrap;/);
  assert.match(rowActionsBlock, /justify-content:\s*flex-end;/);
  assert.match(rowActionsBlock, /pointer-events:\s*none;/);
  assert.match(rowActionsBlock, /z-index:\s*20;/);
  assert.doesNotMatch(rowActionsBlock, /top:\s*-/);

  const hoverMatch = css.match(/\.verseRow:hover\s+\.rowActions[\s\S]*?\{([^}]+)\}/);
  assert.ok(hoverMatch, '.verseRow:hover .rowActions rule should exist');
  assert.match(hoverMatch[1], /opacity:\s*1;/);
  assert.match(hoverMatch[1], /pointer-events:\s*auto;/);
});
