import { test, describe } from 'node:test';
import assert from 'node:assert';
import { NextRequest } from 'next/server';
import { GET as dailyGet } from '../src/app/api/daily/route';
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

  test('GET /api/daily returns dailyVerse.reference and dailyVerse.text', async () => {
    const req = new NextRequest('http://localhost:3000/api/daily');
    const res = await dailyGet(req);
    assert.strictEqual(res.status, 200);
    const body = await res.json();
    assert.strictEqual(body.success, true);
    assert.strictEqual(typeof body.dailyVerse?.reference, 'string');
    assert.ok(body.dailyVerse.reference.trim().length > 0, 'dailyVerse.reference is non-empty');
    assert.strictEqual(typeof body.dailyVerse?.text, 'string');
    assert.ok(body.dailyVerse.text.trim().length > 0, 'dailyVerse.text is non-empty');
  });
});
