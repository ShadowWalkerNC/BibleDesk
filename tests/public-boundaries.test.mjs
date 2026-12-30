import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { GET, POST } from '../src/app/api/system/repair/route.ts';

const read = path => readFileSync(new URL('../src/' + path, import.meta.url), 'utf8');

test('browser maintenance stays retired, including direct calls', async () => {
  assert.equal(GET().status, 405);
  for (const action of ['seed_sample_data', 'rebuild_database']) {
    const result = POST(new Request('https://example.invalid/', {
      method: 'POST', body: JSON.stringify({ action }),
    }));
    assert.equal(result.status, 410);
    assert.equal((await result.json()).success, false);
  }
});

test('public clients have no seeding, restore writes or implicit diagnostic lookup', () => {
  const page = read('app/system/page.tsx');
  assert.doesNotMatch(page, /setItem\(|\.clear\(|method:\s*['"]POST|api\/system/);
  assert.doesNotMatch(read('components/OnboardingModal/OnboardingModal.tsx'), /seed_sample_data|api\/system\/repair/);
  const route = read('app/api/system/diagnostics/route.ts');
  assert.doesNotMatch(route, /NEXT_PUBLIC_|NODE_ENV !==/);
  assert.match(route, /if \(!isAuthorizedDiagnosticsCaller\(user\)\) [^{]*\{[^]*?status: user \? 403 : 401/);
});

test('telemetry uses the existing per-draft form without background delivery', () => {
  assert.match(read('app/telemetry/page.tsx'), /<FeedbackForm telemetry/);
  const form = read('app/feedback/FeedbackForm.tsx');
  assert.match(form, /setLayout\(null\)/);
  assert.doesNotMatch(form, /sendBeacon|localStorage|fetch\(/);
});
