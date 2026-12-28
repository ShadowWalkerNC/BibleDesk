/**
 * lib/tv-position.ts — /tv reading-position store (CLIENT-SAFE, SSR-SAFE).
 *
 * The TV reader is localStorage-first: every chapter open and every scroll
 * stop writes { book, chapter, verse, translation } synchronously, so the
 * position survives WebView process death, app backgrounding, and server
 * restarts with zero network dependency. Loading revalidates against the
 * bundled book metadata, so a stale or hand-edited entry can never crash
 * the reader — it just reads as "no saved position".
 *
 * Deep links reuse the desk's existing shape:
 *   /tv?book=John&chapter=3&verse=16&translation=web
 * (the same book/chapter/verse params /bible already honours; verse is new
 * on /tv). There is deliberately no second ?ref= scheme — see
 * parseTvDeepLink.
 *
 * Pure except for the storage access, which is injectable so node:test can
 * exercise this module without a DOM.
 */

import { BIBLE_BOOKS, getBookChapters } from './books';
import { isPublicTranslation, isStoredTranslation, type TranslationId } from '../types';

export type { TranslationId } from '../types';

export interface TvPosition {
  book: string;
  chapter: number;
  /** 1-based topmost visible verse. */
  verse: number;
  translation: TranslationId;
  updatedAt: string;
}

export interface TvDeepLink {
  book: string;
  chapter: number;
  verse: number;
  translation: TranslationId;
}

/** Same key the TV reader has always used; old entries migrate (verse → 1). */
export const TV_CONTINUE_KEY = 'bd-tv-continue';

/** Minimal storage surface: real localStorage satisfies this, as does the test fake. */
export interface TvStorage {
  getItem(key: string): string | null;
  setItem(key: string, value: string): void;
  removeItem(key: string): void;
}

function defaultStorage(): TvStorage | null {
  try {
    if (typeof localStorage === 'undefined') return null;
    return localStorage;
  } catch {
    return null;
  }
}

function resolveStorage(explicit?: TvStorage | null): TvStorage | null {
  return explicit === undefined ? defaultStorage() : explicit;
}

/** Canonical book name (case-insensitive), or null for unknown books. */
export function canonicalBookName(name: string): string | null {
  const norm = name.trim().toLowerCase();
  if (!norm) return null;
  const found = BIBLE_BOOKS.find((b) => b.name.toLowerCase() === norm);
  return found ? found.name : null;
}

/** Forgiving translation resolution: unknown ids fall back to WEB. */
export function resolveTranslation(value: unknown): TranslationId {
  return isPublicTranslation(value) ? value : 'web';
}

/** Strict positive int (no parseInt prefix tolerance: "3x" is not 3). */
function positiveInt(value: unknown): number | null {
  const n =
    typeof value === 'number'
      ? value
      : typeof value === 'string' && value.trim() !== ''
        ? Number(value)
        : NaN;
  return Number.isInteger(n) && n >= 1 ? (n as number) : null;
}

/**
 * Read the saved position, revalidated against current book metadata so a
 * stale entry (or a server restart with new data) reconciles on load.
 * Returns null when there is nothing usable — never throws.
 */
export function loadTvPosition(storage?: TvStorage | null): TvPosition | null {
  const store = resolveStorage(storage);
  if (!store) return null;
  let raw: string | null;
  try {
    raw = store.getItem(TV_CONTINUE_KEY);
  } catch {
    return null;
  }
  if (!raw) return null;
  let parsed: unknown;
  try {
    parsed = JSON.parse(raw);
  } catch {
    return null;
  }
  if (!parsed || typeof parsed !== 'object') return null;
  const p = parsed as Record<string, unknown>;
  if (typeof p.book !== 'string') return null;
  const book = canonicalBookName(p.book);
  if (!book) return null;
  const chapter = positiveInt(p.chapter);
  if (chapter === null || chapter > getBookChapters(book)) return null;
  // Legacy entries predate verse tracking; resume those at the top.
  const verse = positiveInt(p.verse) ?? 1;
  return {
    book,
    chapter,
    verse,
    translation: isStoredTranslation(p.translation) ? p.translation : 'web',
    updatedAt: typeof p.updatedAt === 'string' ? p.updatedAt : '',
  };
}

/**
 * Persist the position synchronously (instant, offline-tolerant). Invalid
 * book/chapter input is rejected with null and never touches the store, so
 * a bad write cannot wipe a good saved position.
 */
export function saveTvPosition(
  pos: { book: string; chapter: number; verse?: number; translation?: TranslationId | string },
  storage?: TvStorage | null
): TvPosition | null {
  const store = resolveStorage(storage);
  if (!store) return null;
  const book = canonicalBookName(pos.book);
  const chapter = positiveInt(pos.chapter);
  if (!book || chapter === null || chapter > getBookChapters(book)) return null;
  const saved: TvPosition = {
    book,
    chapter,
    verse: positiveInt(pos.verse) ?? 1,
    translation: isStoredTranslation(pos.translation) ? pos.translation : 'web',
    updatedAt: new Date().toISOString(),
  };
  try {
    store.setItem(TV_CONTINUE_KEY, JSON.stringify(saved));
  } catch {
    // Private mode / quota: reading still works, it just is not remembered.
    return null;
  }
  return saved;
}

export function clearTvPosition(storage?: TvStorage | null): void {
  const store = resolveStorage(storage);
  if (!store) return;
  try {
    store.removeItem(TV_CONTINUE_KEY);
  } catch {
    // Whatever the store does, clearing must never break the reader.
  }
}

export interface TvLinkParams {
  book?: string | null;
  chapter?: string | number | null;
  verse?: string | number | null;
  translation?: string | null;
}

const hasNavParam = (v: unknown): boolean => v !== undefined && v !== null && String(v).trim() !== '';

/**
 * Parse the existing deep-link shape (?book=&chapter=&verse=&translation=).
 * Returns null when no navigation params are present (a library launch) or
 * when book/chapter cannot resolve — the caller then shows the library
 * instead of guessing. The verse is forgiving: an unparsable verse opens
 * the chapter top, and an out-of-range verse is clamped by the reader
 * against the loaded passage (only the reader knows the verse count).
 */
export function parseTvDeepLink(params: TvLinkParams): TvDeepLink | null {
  if (!hasNavParam(params.book) && !hasNavParam(params.chapter) && !hasNavParam(params.verse)) {
    return null;
  }
  const book = hasNavParam(params.book) ? canonicalBookName(String(params.book)) : 'John';
  if (!book) return null;
  let chapter = 1;
  if (hasNavParam(params.chapter)) {
    const n = positiveInt(typeof params.chapter === 'number' ? params.chapter : String(params.chapter));
    if (n === null || n > getBookChapters(book)) return null;
    chapter = n;
  }
  const verse = hasNavParam(params.verse)
    ? (positiveInt(typeof params.verse === 'number' ? params.verse : String(params.verse)) ?? 1)
    : 1;
  return { book, chapter, verse, translation: resolveTranslation(params.translation) };
}

/** "John 3:16" — for the resume card, Continue button, and document state. */
export function formatTvRef(pos: { book: string; chapter: number; verse: number }): string {
  return `${pos.book} ${pos.chapter}:${pos.verse}`;
}

/** Canonical deep link for a position; round-trips through parseTvDeepLink. */
export function buildTvQuery(pos: {
  book: string;
  chapter: number;
  verse: number;
  translation: TranslationId | string;
}): string {
  const q = new URLSearchParams({
    book: pos.book,
    chapter: String(pos.chapter),
    verse: String(pos.verse),
    translation: resolveTranslation(pos.translation),
  });
  return `/tv?${q.toString()}`;
}
