import { test, describe } from 'node:test';
import assert from 'node:assert';
import {
  TV_CONTINUE_KEY,
  buildTvQuery,
  canonicalBookName,
  clearTvPosition,
  formatTvRef,
  loadTvPosition,
  parseTvDeepLink,
  resolveTranslation,
  saveTvPosition,
  type TvStorage,
} from '../src/lib/tv-position';

/** In-memory localStorage stand-in: the store never touches the DOM. */
function memStore(initial?: Record<string, string>): TvStorage {
  const data = new Map<string, string>(Object.entries(initial ?? {}));
  return {
    getItem: (k) => (data.has(k) ? data.get(k)! : null),
    setItem: (k, v) => {
      data.set(k, v);
    },
    removeItem: (k) => {
      data.delete(k);
    },
  };
}

/** Private-mode / quota-exceeded stand-in: every access throws. */
function throwingStore(): TvStorage {
  return {
    getItem: () => {
      throw new Error('denied');
    },
    setItem: () => {
      throw new Error('denied');
    },
    removeItem: () => {
      throw new Error('denied');
    },
  };
}

describe('tv position store: save/restore', () => {
  test('round-trips book/chapter/verse/translation and stamps updatedAt', () => {
    const store = memStore();
    const saved = saveTvPosition({ book: 'John', chapter: 3, verse: 16, translation: 'kjv' }, store);
    assert.ok(saved);
    assert.strictEqual(saved.book, 'John');
    assert.strictEqual(saved.chapter, 3);
    assert.strictEqual(saved.verse, 16);
    assert.strictEqual(saved.translation, 'kjv');
    assert.ok(!Number.isNaN(Date.parse(saved.updatedAt)), 'updatedAt is ISO time');
    assert.deepStrictEqual(loadTvPosition(store), saved);
  });

  test('canonicalizes the book name (case-insensitive)', () => {
    const store = memStore();
    const saved = saveTvPosition({ book: '  1 samuel ', chapter: 1, verse: 1 }, store);
    assert.ok(saved);
    assert.strictEqual(saved.book, '1 Samuel');
    assert.strictEqual(loadTvPosition(store)?.book, '1 Samuel');
  });

  test('verse defaults to 1 when omitted or invalid', () => {
    for (const verse of [undefined, 0, -3, 2.5, NaN]) {
      const store = memStore();
      const saved = saveTvPosition({ book: 'John', chapter: 3, verse }, store);
      assert.ok(saved, `verse ${String(verse)} saves`);
      assert.strictEqual(saved.verse, 1, `verse ${String(verse)} coerces to 1`);
    }
  });

  test('migrates legacy entries without a verse to verse 1', () => {
    const store = memStore({
      [TV_CONTINUE_KEY]: JSON.stringify({ book: 'Psalms', chapter: 23, translation: 'web' }),
    });
    assert.deepStrictEqual(loadTvPosition(store), {
      book: 'Psalms',
      chapter: 23,
      verse: 1,
      translation: 'web',
      updatedAt: '',
    });
  });

  test('load returns null for empty, corrupt, or unusable entries — never throws', () => {
    const bad = [
      undefined, // nothing saved
      'not-json{{{',
      '"just a string"',
      '42',
      JSON.stringify({ book: 'Narnia', chapter: 1 }),
      JSON.stringify({ book: 'John', chapter: 0 }),
      JSON.stringify({ book: 'John', chapter: 99 }),
      JSON.stringify({ book: 'John', chapter: '3x' }),
      JSON.stringify({ chapter: 3 }),
      JSON.stringify({ book: 42, chapter: 3 }),
    ];
    for (const raw of bad) {
      const store = raw === undefined ? memStore() : memStore({ [TV_CONTINUE_KEY]: raw });
      assert.strictEqual(loadTvPosition(store), null, `raw: ${raw}`);
    }
  });

  test('save rejects unknown books and out-of-range chapters without touching the store', () => {
    const store = memStore();
    const before = saveTvPosition({ book: 'John', chapter: 3, verse: 16 }, store);
    assert.ok(before);
    assert.strictEqual(saveTvPosition({ book: 'Narnia', chapter: 1 }, store), null);
    assert.strictEqual(saveTvPosition({ book: 'John', chapter: 0 }, store), null);
    assert.strictEqual(saveTvPosition({ book: 'John', chapter: 99 }, store), null);
    assert.strictEqual(saveTvPosition({ book: 'Obadiah', chapter: 2 }, store), null);
    // The good position survived every rejected write.
    assert.deepStrictEqual(loadTvPosition(store), before);
  });

  test('unknown translations fall back to web instead of failing', () => {
    const store = memStore();
    assert.strictEqual(resolveTranslation('vulgate'), 'web');
    assert.strictEqual(resolveTranslation(undefined), 'web');
    assert.strictEqual(resolveTranslation('asv'), 'asv');
    assert.strictEqual(resolveTranslation('kjv'), 'web');
    const saved = saveTvPosition({ book: 'John', chapter: 3, translation: 'vulgate' }, store);
    assert.ok(saved);
    assert.strictEqual(saved.translation, 'web');
    const legacy = memStore({
      [TV_CONTINUE_KEY]: JSON.stringify({ book: 'John', chapter: 3, translation: 'vulgate' }),
    });
    assert.strictEqual(loadTvPosition(legacy)?.translation, 'web');
  });

  test('clear removes the saved position', () => {
    const store = memStore();
    saveTvPosition({ book: 'John', chapter: 3 }, store);
    assert.ok(loadTvPosition(store));
    clearTvPosition(store);
    assert.strictEqual(loadTvPosition(store), null);
  });

  test('storage failures degrade to null — reading never breaks', () => {
    const store = throwingStore();
    assert.strictEqual(loadTvPosition(store), null);
    assert.strictEqual(saveTvPosition({ book: 'John', chapter: 3 }, store), null);
    assert.doesNotThrow(() => clearTvPosition(store));
  });

  test('canonicalBookName rejects blanks and unknown books', () => {
    assert.strictEqual(canonicalBookName('john'), 'John');
    assert.strictEqual(canonicalBookName('Song of Solomon'), 'Song of Solomon');
    assert.strictEqual(canonicalBookName(''), null);
    assert.strictEqual(canonicalBookName('   '), null);
    assert.strictEqual(canonicalBookName('Narnia'), null);
  });
});

describe('tv deep links: existing book/chapter/verse shape', () => {
  test('no navigation params means a library launch (null)', () => {
    assert.strictEqual(parseTvDeepLink({}), null);
    assert.strictEqual(parseTvDeepLink({ translation: 'kjv' }), null);
    assert.strictEqual(parseTvDeepLink({ book: '', chapter: '', verse: '' }), null);
  });

  test('parses a full reference', () => {
    assert.deepStrictEqual(parseTvDeepLink({ book: 'John', chapter: '3', verse: '16' }), {
      book: 'John',
      chapter: 3,
      verse: 16,
      translation: 'web',
    });
  });

  test('book matching is case-insensitive and translation-aware', () => {
    assert.deepStrictEqual(
      parseTvDeepLink({ book: 'psalms', chapter: '23', verse: '1', translation: 'kjv' }),
      { book: 'Psalms', chapter: 23, verse: 1, translation: 'web' }
    );
    assert.deepStrictEqual(parseTvDeepLink({ book: '1 john', chapter: '1' }), {
      book: '1 John',
      chapter: 1,
      verse: 1,
      translation: 'web',
    });
  });

  test('missing chapter/verse default to the top of the book', () => {
    assert.deepStrictEqual(parseTvDeepLink({ book: 'Genesis' }), {
      book: 'Genesis',
      chapter: 1,
      verse: 1,
      translation: 'web',
    });
    assert.deepStrictEqual(parseTvDeepLink({ chapter: '5' }), {
      book: 'John',
      chapter: 5,
      verse: 1,
      translation: 'web',
    });
  });

  test('unresolvable book/chapter rejects the link (library, not a guess)', () => {
    assert.strictEqual(parseTvDeepLink({ book: 'Narnia', chapter: '1' }), null);
    assert.strictEqual(parseTvDeepLink({ book: 'John', chapter: '99' }), null);
    assert.strictEqual(parseTvDeepLink({ book: 'John', chapter: '0' }), null);
    assert.strictEqual(parseTvDeepLink({ book: 'John', chapter: '3x' }), null);
  });

  test('the verse is forgiving: bad verse opens the chapter top', () => {
    assert.deepStrictEqual(parseTvDeepLink({ book: 'John', chapter: '3', verse: 'bogus' }), {
      book: 'John',
      chapter: 3,
      verse: 1,
      translation: 'web',
    });
    // Out-of-range verses still resolve; the reader clamps against the passage.
    assert.deepStrictEqual(parseTvDeepLink({ book: 'John', chapter: '3', verse: '999' }), {
      book: 'John',
      chapter: 3,
      verse: 999,
      translation: 'web',
    });
  });

  test('formatTvRef renders "Book chapter:verse"', () => {
    assert.strictEqual(formatTvRef({ book: 'John', chapter: 3, verse: 16 }), 'John 3:16');
    assert.strictEqual(formatTvRef({ book: '1 Samuel', chapter: 1, verse: 1 }), '1 Samuel 1:1');
  });

  test('buildTvQuery round-trips through parseTvDeepLink', () => {
    const query = buildTvQuery({ book: '1 Samuel', chapter: 17, verse: 4, translation: 'asv' });
    assert.ok(query.startsWith('/tv?'), query);
    const params = Object.fromEntries(new URLSearchParams(query.slice('/tv?'.length)));
    assert.deepStrictEqual(parseTvDeepLink(params), {
      book: '1 Samuel',
      chapter: 17,
      verse: 4,
      translation: 'asv',
    });
  });
});
