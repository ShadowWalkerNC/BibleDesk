import { test } from 'node:test';
import assert from 'node:assert/strict';
import { NextRequest } from 'next/server';
import { GET } from '../src/app/api/bible/search/route';
import { TRANSLATIONS } from '../src/types';

test('text search stays within the selected hosted module, even on no match', async t => {
  const fetch = t.mock.method(globalThis, 'fetch', async () => { throw Error('Unexpected outbound lookup'); });
  const query = async (translation: string, q: string) => {
    const url = new URL('http://localhost/api/bible/search');
    url.search = new URLSearchParams({ translation, q }).toString();
    const response = await GET(new NextRequest(url));
    return { status: response.status, body: await response.json() };
  };
  for (const {id} of TRANSLATIONS) {
    const {status, body} = await query(id, 'faith');
    assert.equal(status, 200, id);
    assert.equal(body.translation, id);
    assert.equal(body.source, 'local');
    assert.ok(body.total >= body.results.length && body.results.length > 0, id);
    assert.equal(new Set(body.results.map((row: {reference: string}) => row.reference)).size, body.results.length);
  }
  const missing = await query('WEB', 'zzzzzzz');
  assert.equal(fetch.mock.callCount(), 0);
  assert.equal(missing.status, 200);
  assert.equal(missing.body.total, 0);
  assert.deepEqual(missing.body.results, []);
  assert.equal((await query('kjv','faith')).status, 400);
  assert.equal((await query('bsb','faith')).status, 400);
});
