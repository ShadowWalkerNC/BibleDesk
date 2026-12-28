'use strict';
// Run against a built reader with QA_BASE_URL and the same Playwright setup as record-demos.cjs.
const assert = require('node:assert/strict');
const { chromium } = require('playwright');

const origin = new URL(process.env.QA_BASE_URL || 'http://localhost:3000').origin;
const editions = ['web', 'asv', 'darby', 'bbe', 'ylt'];
const labels = ['Search', 'AI Study', 'Research', 'Compare', 'Cross-Refs', 'Notes', 'Connected'];
const positionKey = 'bibledesk_last_read_position';

async function checkReader(browser) {
  const context = await browser.newContext({
    viewport: { width: 390, height: 844 }, hasTouch: true, serviceWorkers: 'block',
  });
  try {
    const requests = [];
    await context.route('**/*', route => {
      const request = route.request();
      const url = new URL(request.url());
      if (request.method() !== 'GET' || url.origin !== origin) return route.abort();
      if (url.pathname === '/api/bible/chapter') requests.push(url.searchParams.get('translation'));
      else if (url.pathname.startsWith('/api/')) return route.abort();
      return route.continue();
    });
    const page = await context.newPage();
    page.setDefaultTimeout(15000);
    const study = page.getByRole('button', { name: 'Toggle Study Panel' });
    const list = page.locator('#bibledesk-study-panel [role="tablist"]');
    const tab = name => list.getByRole('tab', { name, exact: true });
    const options = selector => page.locator(selector + ' option').evaluateAll(nodes => nodes.map(n => n.value));

    await page.goto(origin + '/bible');
    await page.locator('#verse-36').waitFor();
    assert.deepEqual(await options('#translation-select'), editions);
    await page.locator('#parallel-toggle').check();
    assert.deepEqual(await options('#translation-b-select'), editions);
    await page.locator('#verse-16 p').waitFor({ state: 'detached' });
    await page.locator('#parallel-toggle').uncheck();
    await page.locator('#verse-16 p').tap();
    await study.tap();
    await list.waitFor();
    await page.evaluate(() => document.fonts.ready);
    assert.deepEqual(await list.getByRole('tab').allTextContents(), labels);
    await tab('Search').focus();
    await page.keyboard.press('End');
    assert.ok(await tab('Connected').evaluate(t => t === document.activeElement));
    assert.equal(await tab('Search').getAttribute('aria-selected'), 'true');
    await page.keyboard.press('ArrowLeft');
    await page.keyboard.press('Enter');
    await page.locator('#notes-textarea').waitFor();
    assert.match(await page.getByRole('tabpanel').innerText(), /John 3:16/);

    for (const [width, height] of [[320, 640], [375, 812], [390, 844], [430, 932], [844, 390], [1280, 800]]) {
      await page.setViewportSize({ width, height });
      await page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(() => done()))));
      const clipped = await list.evaluate(el => {
        const pane = el.closest('#bibledesk-study-panel').getBoundingClientRect();
        return [...el.querySelectorAll('[role="tab"]')].filter(t => {
          const r = t.getBoundingClientRect();
          const hit = document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2);
          return !t.contains(hit) || t.scrollWidth > t.clientWidth + 1 ||
            r.left < Math.max(0, pane.left) || r.right > Math.min(innerWidth, pane.right) ||
            r.top < 0 || r.bottom > innerHeight;
        }).map(t => t.textContent);
      });
      assert.deepEqual(clipped, [], 'Clipped Study tabs at ' + width);
      assert.ok(await tab('Notes').evaluate(t => t === document.activeElement), 'Notes focus at ' + width);
      await tab('Connected').tap();
      await page.getByText('Linked to John 3:16', { exact: true }).waitFor();
      await tab('Notes').tap();
      await page.locator('#notes-textarea').waitFor();
      console.log(width, 'all labels visible, focus retained, Notes and Connected opened for John 3:16');
    }
    await tab('Compare').click();
    const comparison = page.locator('#compare-tab');
    await comparison.getByText('American Standard Version', { exact: true }).waitFor();
    assert.equal(await comparison.locator('p').count(), editions.length);
    assert.doesNotMatch(await comparison.innerText(), /King James|Unavailable|Verse not found/i);
    assert.deepEqual([...new Set(requests)].sort(), [...editions].sort());
    await page.keyboard.press('Escape');
    await page.waitForFunction(() => document.activeElement?.getAttribute('aria-label') === 'Toggle Study Panel');

    // Reload and navigate from a different chapter. A second fetch once reset the target to verse 1.
    await page.evaluate(() => {
      localStorage.setItem('bibledesk_verse_highlights', JSON.stringify({ 'John:3:16': 'yellow' }));
      localStorage.setItem('biblenote:John:3:16', 'Reader QA');
    });
    await page.goto(origin + '/bible?book=John&chapter=4');
    await page.locator('#verse-54').waitFor();
    await page.getByRole('button', { name: 'Toggle Left Panel' }).click();
    const hub = page.locator('#bibledesk-hub-panel');
    await hub.getByRole('button', { name: 'Saved' }).click();
    const previousRequests = requests.length;
    await hub.getByText('John 3:16', { exact: true }).click();
    await hub.getByRole('button', { name: 'Collapse Left Hub' }).click();
    await page.locator('#verse-16 [title="Clear Highlight"]').waitFor({ state: 'attached' });
    await study.click();
    await tab('Notes').click();
    await page.waitForFunction(() => document.querySelector('#notes-textarea')?.value === 'Reader QA');
    assert.equal(requests.length - previousRequests, 1, 'Saved should load the chapter once');
    assert.match(await page.getByRole('tabpanel').innerText(), /John 3:16/);

    // This key exists only in this temporary browser context. Do not submit forms or create records.
    const oldPosition = JSON.stringify({ book: 'Romans', chapter: 8, translation: 'kjv', updatedAt: '2026-01-01' });
    await page.evaluate(([key, value]) => localStorage.setItem(key, value), [positionKey, oldPosition]);
    await page.goto(origin + '/bible');
    await page.locator('#verse-39').waitFor();
    assert.equal(await page.locator('#book-select').inputValue(), 'Romans');
    assert.equal(await page.locator('#chapter-select').inputValue(), '8');
    assert.equal(await page.locator('#translation-select').inputValue(), 'asv');
    assert.equal(await page.evaluate(key => localStorage.getItem(key), positionKey), oldPosition);
    await page.locator('#translation-select').selectOption('web');
    await page.waitForFunction(key => JSON.parse(localStorage.getItem(key)).translation === 'web', positionKey);

    await page.goto(origin + '/bible?tour=1');
    await page.getByRole('button', { name: 'Personalize Study' }).click();
    const dialog = page.getByRole('dialog', { name: 'Welcome to BibleDesk' });
    for (const id of editions) await dialog.getByText('(' + id.toUpperCase() + ')').waitFor();
    assert.doesNotMatch(await dialog.innerText(), /King James|\bKJV\b/i);
    await page.goto(origin + '/tv?book=John&chapter=3&verse=16&translation=kjv');
    await page.getByRole('button', { name: 'WEB', exact: true }).waitFor();
    assert.ok(requests.length && requests.every(id => editions.includes(id)), 'Unexpected chapter edition');
    console.log('Parallel, onboarding, preserved KJV position, explicit edition change and TV fallback passed');
  } finally {
    await context.close();
  }
}

(async () => {
  const browser = await chromium.launch({ channel: process.env.QA_BROWSER_CHANNEL || 'msedge' });
  try {
    await checkReader(browser);
  } finally {
    await browser.close();
  }
})().catch(error => {
  console.error(error);
  process.exitCode = 1;
});
