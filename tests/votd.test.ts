import { test, describe } from 'node:test';
import assert from 'node:assert';
import { getLocalChapter } from '../src/lib/bible-local';
import { getBookChapters } from '../src/lib/books';
import { VOTD_REFS, votdRefFor } from '../src/lib/votd';

describe('verse of the day', () => {
  test('is deterministic per calendar day and walks the rotation', () => {
    const a = votdRefFor(new Date(2026, 9, 28, 8, 0));
    const b = votdRefFor(new Date(2026, 9, 28, 22, 30));
    assert.deepStrictEqual(a, b);
    const refs = new Set(VOTD_REFS.map((r) => `${r.book} ${r.chapter}:${r.verse}`));
    assert.strictEqual(refs.size, VOTD_REFS.length, 'rotation holds no duplicates');
    const seen = new Set<string>();
    for (let d = 1; d <= 31; d++) {
      const r = votdRefFor(new Date(2026, 0, d));
      seen.add(`${r.book} ${r.chapter}:${r.verse}`);
    }
    assert.ok(seen.size > 28, 'consecutive days rotate through distinct verses');
  });

  test('every reference resolves to real local text', () => {
    for (const r of VOTD_REFS) {
      const max = getBookChapters(r.book);
      assert.ok(max > 0, `known book: ${r.book}`);
      assert.ok(r.chapter >= 1 && r.chapter <= max, `chapter in range: ${r.book} ${r.chapter}`);
      const passage = getLocalChapter(r.book, r.chapter, 'web');
      const verse = passage?.verses.find((v) => v.verse === r.verse);
      assert.ok(verse && verse.text.trim().length > 10, `verse text: ${r.book} ${r.chapter}:${r.verse}`);
    }
  });
});
