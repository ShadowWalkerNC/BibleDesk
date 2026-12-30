import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { dictionaryId, derivationParts, matchesTarget, mergeReferences } from '../src/app/bible/study-links.ts';

const read = name => JSON.parse(readFileSync(new URL('../src/data/lexicon/' + name + '.json', import.meta.url)));

test('Only explicit dictionary IDs link. Never infer an alignment from an English word.', () => {
  assert.equal(dictionaryId(' g0025 '), 'G25');
  for (const value of ['mercies', 'loved', 'H2617a', '26', 'G0', 'G25 G26']) {
    assert.equal(dictionaryId(value), null);
  }
  const hebrew = read('hebrew'), greek = read('greek');
  for (const [id, target] of [['H2617', 'H2616'], ['G26', 'G25']]) {
    const source = id.startsWith('H') ? hebrew : greek;
    const parts = derivationParts(source[id].derivation);
    assert.equal(parts.map(p => p.text).join(''), source[id].derivation);
    assert.ok(parts.some(p => p.code === target));
    assert.equal(source[target].number, target);
  }
  for (const id of ['H2617','H2616','G25','G26','G2316']) {
    const entry = (id.startsWith('H') ? hebrew : greek)[id];
    assert.match(entry.lemma, id.startsWith('H') ? /\p{Script=Hebrew}/u : /\p{Script=Greek}/u);
    assert.ok(entry.translit);
  }
  assert.equal(greek.G25.pronunciation, undefined);
});

test('Preserve database destinations, taking previews solely from the selected edition', () => {
  const refs = read('cross_references')['John 3:16'];
  const merged = mergeReferences(refs.slice(0, 5).map(target_reference => ({ target_reference })),
    refs.map(reference => ({ reference, text: '' })));
  assert.deepEqual(merged.map(row => row.reference), refs);
  assert.ok(merged.some(row => row.reference === 'John 3:36'));
  assert.ok(refs.includes('Romans 5:8'));
  const rows = mergeReferences([{ target_reference: 'Romans 5:8' }, {target_reference:'John 3:17', target_text:'unscoped'}],
    [{reference:'Romans 5:8', text:'fixture in selected edition'}]);
  assert.deepEqual(rows.map(row => row.text), ['fixture in selected edition', '']);
  assert.equal(rows[1].reference,'John 3:17');
  assert.equal(mergeReferences([], rows).length,2);
});

test('Reference results never follow a different target into a preview or export', () => {
  const from = { book:'Genesis', chapter:25, verse:1, edition:'web' };
  assert.ok(matchesTarget(from, {...from}));
  for (const other of [null,{...from, chapter:26},{...from,chapter:24,verse:67},
    {...from, verse:2},{...from,book:'Exodus'},{...from,edition:'asv'}]) {
    assert.equal(matchesTarget(other, from),false);
  }
});
