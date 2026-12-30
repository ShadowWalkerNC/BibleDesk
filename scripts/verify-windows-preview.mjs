// Offline preview contract. This check never signs or publishes a release.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { createHash } from 'node:crypto';

const root = new URL('../', import.meta.url);
const read = name => readFileSync(new URL(name, root), 'utf8');
const preview = JSON.parse(read('docs/windows-preview.json'));
const release = await import(new URL('src/lib/windows-release.ts', root));
const page = read('src/app/download/page.tsx');
const readme = read('README.md');
const repo = 'https://github.com/ShadowWalkerNC/BibleDesk/releases';
assert.equal(preview.prerelease, true);
assert.equal(preview.format, 'portable-zip');
assert.equal(preview.platform, 'windows-x64');
assert.equal(preview.tag, release.WINDOWS_ARTIFACT_TAG);
assert.equal(preview.notes, repo + '/tag/' + preview.tag);
assert.equal(preview.notes, release.WINDOWS_NOTES);
assert.equal(preview.download, repo + '/download/' + preview.tag + '/' + preview.name);
assert.equal(preview.download, release.V26_RELEASE_URL);
assert.equal(preview.sha256, release.V26_ZIP_SHA256.toLowerCase());
assert.match(preview.sha256, /^[0-9a-f]{64}$/);
assert.ok(Number.isSafeInteger(preview.bytes) && preview.bytes > 0);
assert.ok(release.WINDOWS_VERSION.includes(preview.tag) && /preview/i.test(release.WINDOWS_VERSION));
assert.ok(page.includes('href={V26_RELEASE_URL}') && page.includes('V26_ZIP_SHA256'));
assert.ok(page.includes(preview.name + ' (' + preview.bytes.toLocaleString('en-US') + ' bytes)'));
for (const value of [preview.notes, preview.name, preview.bytes.toLocaleString('en-US'), preview.sha256]) {
  assert.ok(readme.toLowerCase().includes(value.toLowerCase()), 'Missing README value ' + value);
}

// The installer has a separate immutable identity from the older ZIP.
const setup = JSON.parse(read('docs/windows-1.0.1.json'));
assert.equal(setup.tag, 'v' + setup.version);
assert.equal(setup.notes, repo + '/tag/' + setup.tag);
assert.equal(setup.download, repo + '/download/' + setup.tag + '/' + setup.filename);
assert.equal(setup.signed, false);
assert.equal(setup.automaticUpdates, false);
assert.equal(setup.territory, 'US');
assert.deepEqual(setup.editions.map(e => e.id), ['WEB', 'ASV', 'DBY', 'YLT', 'BSB']);
assert.match(setup.sha256, /^[0-9a-f]{64}$/);
assert.ok(page.includes('href={WINDOWS_SOURCE.download}') && page.includes('WINDOWS_SOURCE.sha256'));
for (const value of [setup.download, setup.notes, setup.sha256, setup.bytes.toLocaleString('en-US')]) {
  assert.ok(readme.includes(value), 'Missing installer value ' + value);
}
assert.deepEqual(Object.keys(setup.screenshots).sort(), ['editions', 'feedback', 'reader', 'telemetry', 'updates']);
for (const image of Object.values(setup.screenshots)) {
  assert.ok(image.url.startsWith('/screenshots/' + setup.version + '/'));
  const bytes = readFileSync(new URL('public' + image.url, root));
  assert.equal(bytes.length, image.bytes);
  assert.equal(createHash('sha256').update(bytes).digest('hex'), image.sha256);
}
if (process.argv[3]) {
  const stable = JSON.parse(readFileSync(process.argv[3], 'utf8'));
  assert.equal(stable.tag_name, setup.tag);
  assert.equal(stable.html_url, setup.notes);
  assert.equal(stable.prerelease, false);
  assert.equal(stable.draft, false);
  const installers = stable.assets.filter(file => file.name.endsWith('.exe'));
  assert.equal(installers.length, 1);
  const [file] = installers;
  assert.equal(file.browser_download_url, setup.download);
  assert.equal(file.size, setup.bytes);
  assert.equal(file.digest, 'sha256:' + setup.sha256);
  assert.equal(file.state, 'uploaded');
}
console.log('Windows installer matched', setup.tag, setup.filename, setup.bytes, 'bytes');

// Optional read-only snapshot of GitHub's releases/tags response.
if (process.argv[2]) {
  const github = JSON.parse(readFileSync(process.argv[2], 'utf8'));
  assert.equal(github.tag_name, preview.tag);
  assert.equal(github.html_url, preview.notes);
  assert.equal(github.draft, false);
  assert.equal(github.prerelease, true);
  const matches = github.assets.filter(item => item.name === preview.name);
  assert.equal(matches.length, 1);
  const [file] = matches;
  assert.equal(file.state, 'uploaded');
  assert.equal(file.digest, 'sha256:' + preview.sha256);
  assert.equal(file.size, preview.bytes);
  assert.equal(file.browser_download_url, preview.download);
}
console.log('Windows preview matched', preview.tag, preview.name, preview.bytes, 'bytes');
