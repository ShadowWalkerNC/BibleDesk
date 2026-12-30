// Offline preview contract. This check never signs or publishes a release.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';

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
