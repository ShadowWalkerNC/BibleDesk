import { test } from 'node:test';
import assert from 'node:assert/strict';
import { loadPrayerCareStore } from '../src/lib/prayerCareLocal.ts';
import { DEFAULT_MAP_PINS } from '../src/types/map.ts';

test('Atlas never supplies a prayer on behalf of a reader', () => {
  assert.equal(DEFAULT_MAP_PINS.length, 0);
});

test('Prayer Circle starts empty, reads without writes and preserves saved records', t => {
  const empty = { contacts: [], commitments: [], checkins: [], followups: [] };
  assert.deepEqual(loadPrayerCareStore(), empty);
  let raw = null;
  let writes = 0;
  const storage = {
    getItem(key) { assert.equal(key, 'bibledesk_prayer_circle_v1'); return raw; },
    setItem() { writes++; },
  };
  const previous = ['window', 'localStorage'].map(key => [key, Object.getOwnPropertyDescriptor(globalThis, key)]);
  t.after(() => {
    for (const [key, value] of previous) {
      if (value) Object.defineProperty(globalThis, key, value);
      else delete globalThis[key];
    }
  });
  Object.defineProperty(globalThis, 'window', { configurable: true, value: { localStorage: storage } });
  Object.defineProperty(globalThis, 'localStorage', { configurable: true, value: storage });
  assert.deepEqual(loadPrayerCareStore(), empty);
  raw = JSON.stringify({ contacts: [{ id: 'default-contact-1', display_name: 'Edited locally' }] });
  assert.deepEqual(loadPrayerCareStore(), { ...empty, ...JSON.parse(raw) });
  raw = '{broken';
  assert.deepEqual(loadPrayerCareStore(), empty);
  storage.getItem = () => { throw new Error('Storage unavailable'); };
  assert.deepEqual(loadPrayerCareStore(), empty);
  assert.equal(writes, 0);
});
