import { test } from 'node:test';
import assert from 'node:assert/strict';
import { prepareDraft } from '../src/app/feedback/draft.ts';

const draft = (context, share = false) => prepareDraft('Idea', 'Larger controls', 'Fictional example', share, context);

test('omitting support context keeps the existing feedback format and private default', () => {
  assert.equal(draft().body, 'BibleDesk feedback v1\nSource: Web\nTopic: Idea\nRedacted public issue: No\nSummary: Larger controls\n\nFictional example');
  assert.doesNotMatch(draft(undefined, true).body, /Window group|Website version/);
});

test('only approved public fields enter the reviewed email body', () => {
  for (const layout of ['wide', 'compact']) {
    const { body, url } = draft({ version: '1.0.0', layout, extra: 'never-copy' });
    assert.ok(body.includes('Website version: 1.0.0\nWindow group: ' + layout));
    assert.match(body, /Redacted public issue: No/);
    assert.doesNotMatch(body, /never-copy/);
    const link = new URL(url);
    assert.equal(link.pathname, 'shadowwalkernc@muse.ai');
    assert.equal(link.searchParams.get('body').replaceAll('\r\n', '\n'), body);
  }
});

test('invalid or unreviewable inputs omit context', () => {
  for (const value of [{version:'1.0.0\nextra', layout:'compact'}, {version:'1.0.0', layout:'1024x576'}]) {
    assert.equal(draft(value).body, draft().body);
  }
  assert.equal(prepareDraft('Issue', '', '', false, { version:'1.0.0', layout:'wide' }).body, '');
});
