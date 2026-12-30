import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import test from 'node:test';

const root = process.cwd();
const read = (rel: string) => fs.readFileSync(path.join(root, rel), 'utf8');

test('BibleDesk /bible mobile Study/Hub sheets provide visible drawer, touch close, Escape, and focus return', () => {
  const tsx = read('src/app/bible/page.tsx');
  assert.match(tsx, /function openStudyPanel\(/);
  assert.match(tsx, /function closeStudyPanel\(/);
  assert.match(tsx, /function openHubPanel\(/);
  assert.match(tsx, /function closeHubPanel\(/);
  assert.match(tsx, /aria-label="Close Study Sheet"/);
  assert.match(tsx, /aria-label="Close Study Hub"/);
  assert.match(tsx, /aria-expanded=\{showRightStudy\}/);
  assert.match(tsx, /aria-controls="bibledesk-study-panel"/);
  assert.match(tsx, /aria-controls="bibledesk-hub-panel"/);
  assert.match(tsx, /e\.key !== 'Escape'/);
  // Verse quick actions must actually open the Study drawer instead of only changing hidden tab state
  assert.match(tsx, /openStudyPanel\('references', e\.currentTarget\)/);
  assert.match(tsx, /openStudyPanel\('compare', e\.currentTarget\)/);
  // Focus return calls target?.focus()
  assert.match(tsx, /studyCloseBtnRef\.current\?\.focus\(\)/);
  assert.match(tsx, /target\?\.focus\(\)/);
});

test('Study tabs wrap in the drawer and sheet, with one tab stop and manual keyboard activation', () => {
  const css = read('src/app/bible/page.module.css');
  const tsx = read('src/app/bible/page.tsx');
  assert.ok(/\.tabsHeader\s*\{[^}]*flex-wrap:\s*wrap;/.test(css), 'wrap instead of clipping the last tabs');
  assert.doesNotMatch(css, /\.tabsHeader\s*\{[^}]*(?:nowrap|overflow-x:\s*auto)/);
  assert.match(css, /\.tabLink:focus-visible[^{]*\{[^}]*outline:/);
  assert.match(tsx, /role="tablist"[\s\S]*?aria-label="Study tools"/);
  assert.match(tsx, /tabIndex=\{activeTab === id \? 0 : -1\}/);
  for (const key of ['ArrowLeft', 'ArrowRight', 'Home', 'End']) {
    assert.ok(tsx.includes("'" + key + "'"), key);
  }
  assert.match(tsx, /aria-controls="study-tabpanel"/);
  assert.match(tsx, /id="study-tabpanel"[\s\S]*?role="tabpanel"[\s\S]*?aria-labelledby=/);
});

test('BibleDesk mobile and phone-landscape CSS keeps header compact, sheet fixed inside viewport, and nav non-overflowing at 320px', () => {
  const bibleCss = read('src/app/bible/page.module.css');
  assert.match(bibleCss, /@media \(max-width: 767px\), \(max-height: 520px\) and \(max-width: 932px\)/);
  assert.match(bibleCss, /grid-template-columns:\s*minmax\(0,\s*1\.35fr\)\s*minmax\(0,\s*0\.65fr\)\s*minmax\(0,\s*1fr\)/);
  assert.match(bibleCss, /\.mobileSheetCloseBtn\s*\{[\s\S]*?min-width:\s*44px;[\s\S]*?min-height:\s*44px;/);
  assert.match(bibleCss, /\.studyPanel,\s*\.leftHubPanel\s*\{[\s\S]*?position:\s*fixed;[\s\S]*?max-height:\s*82dvh;/);

  const sidebarCss = read('src/components/Sidebar/Sidebar.module.css');
  assert.match(sidebarCss, /\.mobileNavItem\s*\{[\s\S]*?flex:\s*1 1 0;[\s\S]*?background:\s*transparent;[\s\S]*?border:\s*none;[\s\S]*?min-width:\s*0;/);
  assert.match(sidebarCss, /\.mobileMoreBtn\s*\{[\s\S]*?flex:\s*1 1 0;[\s\S]*?min-width:\s*0;/);
  assert.match(sidebarCss, /@media \(max-width: 768px\), \(max-height: 520px\) and \(max-width: 932px\)/);

  const shellCss = read('src/components/AppShell/AppShell.module.css');
  assert.match(shellCss, /@media \(max-width: 768px\), \(max-height: 520px\) and \(max-width: 932px\)/);
});
