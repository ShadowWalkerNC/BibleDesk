// Verse of the day: a curated rotation resolved through the same local text the
// reader uses. Pure date math, no secrets: safe to import on client and server.
export interface VotdRef {
  book: string;
  chapter: number;
  verse: number;
}

export const VOTD_REFS: VotdRef[] = [
  { book: 'Genesis', chapter: 1, verse: 1 },
  { book: 'Psalms', chapter: 23, verse: 1 },
  { book: 'Psalms', chapter: 46, verse: 1 },
  { book: 'Psalms', chapter: 91, verse: 1 },
  { book: 'Psalms', chapter: 118, verse: 24 },
  { book: 'Psalms', chapter: 119, verse: 105 },
  { book: 'Proverbs', chapter: 3, verse: 5 },
  { book: 'Isaiah', chapter: 40, verse: 31 },
  { book: 'Isaiah', chapter: 41, verse: 10 },
  { book: 'Jeremiah', chapter: 29, verse: 11 },
  { book: 'Lamentations', chapter: 3, verse: 22 },
  { book: 'Micah', chapter: 6, verse: 8 },
  { book: 'Matthew', chapter: 5, verse: 16 },
  { book: 'Matthew', chapter: 11, verse: 28 },
  { book: 'John', chapter: 1, verse: 1 },
  { book: 'John', chapter: 3, verse: 16 },
  { book: 'John', chapter: 8, verse: 12 },
  { book: 'John', chapter: 10, verse: 10 },
  { book: 'John', chapter: 14, verse: 6 },
  { book: 'Romans', chapter: 8, verse: 28 },
  { book: 'Romans', chapter: 10, verse: 9 },
  { book: '1 Corinthians', chapter: 13, verse: 4 },
  { book: 'Galatians', chapter: 5, verse: 22 },
  { book: 'Ephesians', chapter: 2, verse: 8 },
  { book: 'Philippians', chapter: 4, verse: 13 },
  { book: '2 Timothy', chapter: 1, verse: 7 },
  { book: 'Hebrews', chapter: 11, verse: 1 },
  { book: 'James', chapter: 1, verse: 5 },
  { book: '1 Peter', chapter: 5, verse: 7 },
  { book: '1 John', chapter: 4, verse: 8 },
  { book: 'Revelation', chapter: 21, verse: 4 },
];

/** Today's reference: the day of the year walks the rotation. */
export function votdRefFor(date: Date = new Date()): VotdRef {
  const start = new Date(date.getFullYear(), 0, 0).getTime();
  const day = Math.floor((date.getTime() - start) / 86400000);
  return VOTD_REFS[day % VOTD_REFS.length];
}
