'use client';

import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { BIBLE_BOOKS, getBookChapters, getNextChapter, getPrevChapter } from '@/lib/books';
import {
  buildTvQuery,
  formatTvRef,
  loadTvPosition,
  resolveTranslation,
  saveTvPosition,
  type TranslationId,
  type TvPosition,
} from '@/lib/tv-position';
import { TRANSLATIONS, type BiblePassage } from '@/types';
import { votdRefFor, type VotdRef } from '@/lib/votd';
import styles from './page.module.css';

type View = 'books' | 'chapters' | 'read';
type Testament = 'OT' | 'NT';

interface ChapterResponse {
  passage?: BiblePassage;
  maxChapters?: number;
}

async function fetchChapter(book: string, chapter: number, translation: string): Promise<ChapterResponse> {
  const res = await fetch(
    `/api/bible/chapter?book=${encodeURIComponent(book)}&chapter=${chapter}&translation=${translation}`
  );
  if (!res.ok) throw new Error(`Could not load ${book} ${chapter}.`);
  return (await res.json()) as ChapterResponse;
}

function testamentOf(book: string): Testament {
  return BIBLE_BOOKS.find((b) => b.name === book)?.testament === 'NT' ? 'NT' : 'OT';
}

/** Keep the URL a working deep link for the current position (same-document, no reload). */
function syncTvUrl(pos: TvPosition): void {
  try {
    window.history.replaceState(null, '', buildTvQuery(pos));
  } catch {
    // A WebView without history still keeps the position in localStorage.
  }
}

interface TvReaderProps {
  initialBook: string;
  initialChapter: number;
  initialVerse: number;
  /** Explicit verse target (deep link); null means "top of chapter, no highlight". */
  initialVerseTarget: number | null;
  initialTranslation: TranslationId;
  initialPassage: BiblePassage | null;
  initialMaxChapters: number;
  initialView: View;
  initialVotdRef: VotdRef;
  initialVotdText: string | null;
}

export default function TvReader({
  initialBook,
  initialChapter,
  initialVerse,
  initialVerseTarget,
  initialTranslation,
  initialPassage,
  initialMaxChapters,
  initialView,
  initialVotdRef,
  initialVotdText,
}: TvReaderProps) {
  const [view, setView] = useState<View>(initialView);
  const [book, setBook] = useState(initialBook);
  const [chapter, setChapter] = useState(initialChapter);
  const [verse, setVerse] = useState(initialVerse);
  const [highlightVerse, setHighlightVerse] = useState<number | null>(initialVerseTarget);
  const [translation, setTranslation] = useState<TranslationId>(initialTranslation);
  const [passage, setPassage] = useState<BiblePassage | null>(initialPassage);
  const [maxChapters, setMaxChapters] = useState(initialMaxChapters);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  // Hydrate saved TV position after mount so SSR and initial client render match.
  const [continued, setContinued] = useState<TvPosition | null>(null);
  const [showResume, setShowResume] = useState(false);
  const [testament, setTestament] = useState<Testament>('OT');

  useEffect(() => {
    const saved = loadTvPosition();
    if (!saved) return;
    // Display an available edition without migrating the saved position on startup.
    setContinued({ ...saved, translation: resolveTranslation(saved.translation) });
    setTestament(testamentOf(saved.book));
    if (initialView === 'books') {
      setShowResume(true);
    }
  }, [initialView]);
  const rootRef = useRef<HTMLDivElement>(null);
  const versesRef = useRef<HTMLDivElement>(null);
  const verseEls = useRef(new Map<number, HTMLElement>());
  const scrollRaf = useRef(0);
  const votdRef = useMemo(() => votdRefFor(), []);
  const [votd, setVotd] = useState({ text: initialVotdText, translation: initialTranslation, ref: initialVotdRef });
  const chRefs = useRef(new Map<number, HTMLButtonElement>());

  // Ref mirrors so stable callbacks and hide-flushes always see the live
  // position without resubscribing on every verse change.
  const verseRef = useRef(initialVerse);
  const posRef = useRef({ book: initialBook, chapter: initialChapter, translation: initialTranslation });
  const viewRef = useRef<View>(initialView);
  // Last requested chapter: "Try again" retries the intended target (a failed
  // resume must not fall back to the library's placeholder chapter).
  const lastTarget = useRef({
    book: initialBook,
    chapter: initialChapter,
    verse: initialVerse,
    translation: initialTranslation,
    highlight: initialVerseTarget != null,
  });
  useEffect(() => {
    posRef.current = { book, chapter, translation };
    viewRef.current = view;
  });

  const updateVerse = useCallback((v: number) => {
    verseRef.current = v;
    setVerse(v);
  }, []);

  const openChapter = useCallback(
    async (
      nextBook: string,
      nextChapter: number,
      nextTranslation: TranslationId,
      opts?: { verse?: number; highlight?: boolean }
    ) => {
      // Save-then-go: when leaving the reader, persist the live scroll verse
      // before fetching, so a failed load or a process death mid-navigation
      // never loses it. From the library grids there is no live position —
      // saving the placeholder state would clobber the real one.
      if (viewRef.current === 'read') {
        saveTvPosition({
          book: posRef.current.book,
          chapter: posRef.current.chapter,
          verse: verseRef.current,
          translation: posRef.current.translation,
        });
      }
      lastTarget.current = {
        book: nextBook,
        chapter: nextChapter,
        verse: opts?.verse ?? 1,
        translation: nextTranslation,
        highlight: opts?.highlight ?? false,
      };
      setLoading(true);
      setError(null);
      try {
        const data = await fetchChapter(nextBook, nextChapter, nextTranslation);
        if (!data.passage) throw new Error(`Could not load ${nextBook} ${nextChapter}.`);
        // Reconcile the requested verse against the chapter that actually
        // arrived (translations differ in verse counts).
        const maxVerse = Math.max(...data.passage.verses.map((v) => v.verse));
        const target = Math.min(Math.max(opts?.verse ?? 1, 1), maxVerse);
        setBook(nextBook);
        setChapter(nextChapter);
        setTranslation(nextTranslation);
        setPassage(data.passage);
        setMaxChapters(data.maxChapters ?? getBookChapters(nextBook));
        updateVerse(target);
        setHighlightVerse(opts?.highlight ? target : null);
        setView('read');
        const saved = saveTvPosition({
          book: nextBook,
          chapter: nextChapter,
          verse: target,
          translation: nextTranslation,
        });
        if (saved) {
          setContinued(saved);
          syncTvUrl(saved);
        }
      } catch (e) {
        setError(e instanceof Error ? e.message : 'Could not load that chapter.');
      } finally {
        setLoading(false);
      }
    },
    [updateVerse]
  );

  const stepChapter = useCallback(
    (dir: 1 | -1) => {
      const next = dir === 1 ? getNextChapter(book, chapter) : getPrevChapter(book, chapter);
      if (next) void openChapter(next.book, next.chapter, translation);
    },
    [book, chapter, translation, openChapter]
  );

  const cycleTranslation = useCallback(() => {
    const ids = TRANSLATIONS.map((t) => t.id);
    const next = ids[(ids.indexOf(translation) + 1) % ids.length];
    // A translation switch is the same place in different words: keep the verse.
    void openChapter(book, chapter, next, { verse: verseRef.current });
  }, [book, chapter, translation, openChapter]);

  const goUp = useCallback(() => {
    setError(null);
    setView((v) => (v === 'read' ? 'chapters' : v === 'chapters' ? 'books' : v));
  }, []);

  const resume = useCallback(() => {
    setShowResume(false);
    if (!continued) return;
    void openChapter(continued.book, continued.chapter, continued.translation, {
      verse: continued.verse,
      highlight: true,
    });
  }, [continued, openChapter]);

  const dismissResume = useCallback(() => {
    setShowResume(false);
    // The overlay owned focus; plant it back on the library entry.
    requestAnimationFrame(() => {
      rootRef.current?.querySelector<HTMLElement>('[data-tv-entry]')?.focus();
    });
  }, []);

  const retryLast = useCallback(() => {
    const t = lastTarget.current;
    void openChapter(t.book, t.chapter, t.translation, { verse: t.verse, highlight: t.highlight });
  }, [openChapter]);

  // Back is owned by the page, not by session history: the TV shell forwards
  // the remote's Back button as a synthetic 'GoBack' keydown (the WebView's
  // own back list proved unreliable on real firmware), and the handler below
  // walks views up or asks the shell to exit from the top screen.

  // Deep-linked chapter whose server render found no local text: fall back to the API.
  useEffect(() => {
    if (view === 'read' && !passage && !loading)
      void openChapter(
        book,
        chapter,
        translation,
        initialVerseTarget != null ? { verse: initialVerseTarget, highlight: true } : undefined
      );
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // Focus the view's entry point whenever the view changes, so the D-pad is
  // never left focusing a control that just unmounted. The resume overlay
  // renders first, so its Resume button wins while it is shown.
  useEffect(() => {
    rootRef.current?.querySelector<HTMLElement>('[data-tv-entry]')?.focus();
  }, [view, showResume]);

  // Land on the target verse (deep link, resume, verse-of-the-day) or the
  // top after an ordinary chapter open. Direct scrollTop math keeps the
  // scroll inside the reader region — scrollIntoView would also move the page.
  useEffect(() => {
    if (view !== 'read' || !passage) return;
    const scroller = versesRef.current;
    if (!scroller) return;
    if (highlightVerse != null) {
      const el = verseEls.current.get(highlightVerse);
      if (el) scroller.scrollTop = Math.max(0, el.offsetTop - scroller.clientHeight * 0.35);
    } else {
      scroller.scrollTop = 0;
    }
  }, [view, passage, highlightVerse]);

  // Track the topmost visible verse while scrolling and persist it at most
  // once per frame: instant, localStorage-only, no network.
  const onVersesScroll = useCallback(() => {
    const scroller = versesRef.current;
    if (!scroller || scrollRaf.current) return;
    scrollRaf.current = requestAnimationFrame(() => {
      scrollRaf.current = 0;
      const top = scroller.scrollTop;
      let current = 1;
      // verseEls inserts in verse order, so the first verse laid out below
      // the fold ends the scan.
      for (const [num, el] of verseEls.current) {
        if (el.offsetTop <= top + 8) current = Math.max(current, num);
        else break;
      }
      if (current !== verseRef.current) {
        verseRef.current = current;
        setVerse(current);
        const saved = saveTvPosition({
          book: posRef.current.book,
          chapter: posRef.current.chapter,
          verse: current,
          translation: posRef.current.translation,
        });
        if (saved) {
          setContinued(saved);
          syncTvUrl(saved);
        }
      }
    });
  }, []);

  // Backgrounding and process death: flush the live position on hide. Writes
  // are synchronous, so the verse survives even if the WebView dies mid-page.
  useEffect(() => {
    const flush = () => {
      saveTvPosition({
        book: posRef.current.book,
        chapter: posRef.current.chapter,
        verse: verseRef.current,
        translation: posRef.current.translation,
      });
    };
    const onVisibility = () => {
      if (document.visibilityState === 'hidden') flush();
    };
    document.addEventListener('visibilitychange', onVisibility);
    window.addEventListener('pagehide', flush);
    return () => {
      document.removeEventListener('visibilitychange', onVisibility);
      window.removeEventListener('pagehide', flush);
    };
  }, []);

  // D-pad navigation: the TV shell forwards remote presses as synthetic
  // keydowns (the WebView consumes the real ones for its own traversal and
  // never delivers them to the page). Arrows move focus spatially between
  // buttons and the reader scroll region; synthetic Enter activates; Escape
  // and the shell's synthetic GoBack walk up a level. Nothing here assumes
  // platform spatial navigation.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const root = rootRef.current;
      if (!root) return;
      // Resume card owns the remote: OK resumes, any other key dismisses to
      // the library (including Back — it must not exit the app from here).
      if (showResume && continued) {
        e.preventDefault();
        if (e.key === 'Enter') resume();
        else dismissResume();
        return;
      }
      if (e.key === 'Escape') {
        e.preventDefault();
        goUp();
        return;
      }
      if (e.key === 'GoBack') {
        e.preventDefault();
        if (view !== 'books') {
          goUp();
        } else {
          const shell = (window as unknown as { tvShell?: { exitApp(): void } }).tvShell;
          if (shell) shell.exitApp();
        }
        return;
      }
      const active = document.activeElement as HTMLElement | null;
      if (!active || active === document.body || !root.contains(active)) {
        // No usable focus (cold start): plant it on the view entry instead.
        root.querySelector<HTMLElement>('[data-tv-entry]')?.focus();
        return;
      }
      if (e.key === 'Enter') {
        // Synthetic Enter from the TV shell is never trusted: activate
        // explicitly, since the shell consumed the press that would have
        // clicked natively. A real Enter falls through to the browser's click.
        if (!e.isTrusted) active.click();
        return;
      }
      if (!['ArrowUp', 'ArrowDown', 'ArrowLeft', 'ArrowRight'].includes(e.key)) return;
      e.preventDefault();

      // Inside the reader, up/down scrolls until the edge, then moves focus on.
      if (active.hasAttribute('data-tv-scroll') && (e.key === 'ArrowUp' || e.key === 'ArrowDown')) {
        const top = active.scrollTop <= 0;
        const bottom = active.scrollTop + active.clientHeight >= active.scrollHeight - 2;
        if ((e.key === 'ArrowUp' && !top) || (e.key === 'ArrowDown' && !bottom)) {
          active.scrollBy({ top: e.key === 'ArrowUp' ? -active.clientHeight * 0.8 : active.clientHeight * 0.8 });
          return;
        }
      }

      const focusables = [...root.querySelectorAll<HTMLElement>('button, [data-tv-scroll]')].filter(
        (el) => !el.hasAttribute('disabled') && el.getBoundingClientRect().width > 0
      );
      const r = active.getBoundingClientRect();
      const cx = r.left + r.width / 2;
      const cy = r.top + r.height / 2;
      let best: HTMLElement | null = null;
      let bestScore = Infinity;
      for (const el of focusables) {
        if (el === active) continue;
        const b = el.getBoundingClientRect();
        const ex = b.left + b.width / 2;
        const ey = b.top + b.height / 2;
        const dx = ex - cx;
        const dy = ey - cy;
        const inDir =
          e.key === 'ArrowUp' ? ey < cy - 4
          : e.key === 'ArrowDown' ? ey > cy + 4
          : e.key === 'ArrowLeft' ? ex < cx - 4
          : ex > cx + 4;
        if (!inDir) continue;
        // Primary axis distance dominates; cross-axis misalignment penalized.
        const primary = e.key === 'ArrowUp' || e.key === 'ArrowDown' ? Math.abs(dy) : Math.abs(dx);
        const cross = e.key === 'ArrowUp' || e.key === 'ArrowDown' ? Math.abs(dx) : Math.abs(dy);
        const score = primary + cross * 2.5;
        if (score < bestScore) {
          bestScore = score;
          best = el;
        }
      }
      best?.focus();
      best?.scrollIntoView({ block: 'nearest' });
    };
    document.addEventListener('keydown', onKey);
    return () => document.removeEventListener('keydown', onKey);
  }, [goUp, view, showResume, continued, resume, dismissResume]);

  // The daily verse follows the reader's translation and the calendar day.
  useEffect(() => {
    const sameRef =
      votd.ref.book === votdRef.book &&
      votd.ref.chapter === votdRef.chapter &&
      votd.ref.verse === votdRef.verse;
    if (sameRef && votd.translation === translation) return;
    let dead = false;
    fetchChapter(votdRef.book, votdRef.chapter, translation)
      .then((d) => {
        if (!dead)
          setVotd({ ref: votdRef, translation, text: d.passage?.verses.find((v) => v.verse === votdRef.verse)?.text ?? null });
      })
      .catch(() => {
        if (!dead) setVotd({ ref: votdRef, translation, text: null });
      });
    return () => {
      dead = true;
    };
  }, [translation, votd, votdRef]);

  const translationName = TRANSLATIONS.find((t) => t.id === translation)?.name ?? translation;
  const continuedTranslationName =
    TRANSLATIONS.find((t) => t.id === continued?.translation)?.name ?? continued?.translation;
  const books = useMemo(() => BIBLE_BOOKS.filter((b) => b.testament === testament), [testament]);
  const chapterCount = getBookChapters(book);
  // Long books get a jump strip (Psalms: 150 chapters is a long scroll).
  const ranges = useMemo<[number, number][]>(() => {
    if (chapterCount <= 30) return [];
    const out: [number, number][] = [];
    for (let s = 1; s <= chapterCount; s += 10) out.push([s, Math.min(s + 9, chapterCount)]);
    return out;
  }, [chapterCount]);

  const jumpToChapter = useCallback((first: number) => {
    const el = chRefs.current.get(first);
    el?.focus();
    el?.scrollIntoView({ block: 'center' });
  }, []);

  return (
    <div ref={rootRef} className={styles.root} data-tv-root>
      {showResume && continued && view === 'books' && (
        <div className={styles.resume} role="dialog" aria-label="Pick up where you left off">
          <p className={styles.resumeTitle}>Pick up where you left off</p>
          <p className={styles.resumeRef}>
            {formatTvRef(continued)} · {continuedTranslationName}
          </p>
          <p className={styles.resumeHint}>OK resumes · any other key opens the library</p>
          <div className={styles.resumeRow}>
            <button type="button" data-tv-entry className={styles.resumeGo} onClick={resume}>
              Resume {formatTvRef(continued)}
            </button>
            <button type="button" onClick={dismissResume}>
              Library
            </button>
          </div>
        </div>
      )}
      {loading && (
        <div className={styles.status} role="status">
          Loading…
        </div>
      )}
      {error && !loading && (
        <div className={styles.status} role="alert">
          <p>{error}</p>
          <button type="button" data-tv-entry onClick={retryLast}>
            Try again
          </button>
          <button type="button" onClick={goUp}>
            Back
          </button>
        </div>
      )}

      {!loading && !error && view === 'books' && (
        <section aria-label="Books">
          <Brand />
          {continued && (
            <button
              type="button"
              data-tv-entry
              className={styles.continue}
              onClick={() => void openChapter(continued.book, continued.chapter, continued.translation, {
                verse: continued.verse,
                highlight: true,
              })}
            >
              Continue: {formatTvRef(continued)}
            </button>
          )}
          {votd.text && (
            <button
              type="button"
              className={styles.votd}
              onClick={() => void openChapter(votdRef.book, votdRef.chapter, translation, {
                verse: votdRef.verse,
                highlight: true,
              })}
            >
              <span className={styles.votdLabel}>Verse of the day</span>
              <span className={styles.votdText}>“{votd.text}”</span>
              <span className={styles.votdRef}>
                {votdRef.book} {votdRef.chapter}:{votdRef.verse} · {translationName}
              </span>
            </button>
          )}
          <div className={styles.seg} role="group" aria-label="Testament">
            {(['OT', 'NT'] as Testament[]).map((t, i) => (
              <button
                key={t}
                type="button"
                aria-pressed={testament === t}
                data-tv-entry={!continued && i === 0 ? '' : undefined}
                onClick={() => setTestament(t)}
              >
                {t === 'OT' ? 'Old Testament' : 'New Testament'}
              </button>
            ))}
          </div>
          <h2 className={styles.section}>
            {testament === 'OT' ? 'Old Testament' : 'New Testament'} · {books.length} books
          </h2>
          <div className={styles.grid}>
            {books.map((b) => (
              <button
                key={b.name}
                type="button"
                className={styles.cell}
                onClick={() => {
                  setBook(b.name);
                  setView('chapters');
                }}
              >
                {b.name}
              </button>
            ))}
          </div>
          <p className={styles.foot}>Arrows move · OK opens · Back leaves</p>
        </section>
      )}

      {!loading && !error && view === 'chapters' && (
        <section aria-label="Chapters">
          <Brand compact />
          <h1 className={styles.title}>{book}</h1>
          <p className={styles.hint}>{chapterCount} chapters — pick one</p>
          {ranges.length > 0 && (
            <div className={styles.jump} role="group" aria-label="Jump to chapter">
              {ranges.map(([s, e]) => (
                <button key={s} type="button" onClick={() => jumpToChapter(s)}>
                  {s}–{e}
                </button>
              ))}
            </div>
          )}
          <div className={styles.gridNum}>
            {Array.from({ length: chapterCount }, (_, i) => i + 1).map((ch) => (
              <button
                key={ch}
                type="button"
                data-tv-entry={ch === 1 ? '' : undefined}
                ref={(el) => {
                  if (el) chRefs.current.set(ch, el);
                  else chRefs.current.delete(ch);
                }}
                className={styles.cell}
                onClick={() => void openChapter(book, ch, translation)}
              >
                {ch}
              </button>
            ))}
          </div>
          <div className={styles.bar}>
            <button type="button" onClick={goUp}>
              Books
            </button>
          </div>
        </section>
      )}

      {!loading && !error && view === 'read' && passage && (
        <section aria-label="Reading" className={styles.read}>
          <Brand compact />
          <div className={styles.readHead}>
            <h1 className={styles.title}>
              {book} {chapter}
            </h1>
            <p className={styles.meta}>
              {translationName} · Chapter {chapter} of {maxChapters} · Verse {verse}
            </p>
          </div>
          <div
            className={styles.verses}
            data-tv-scroll
            data-tv-entry
            tabIndex={0}
            role="region"
            aria-label={`${book} ${chapter}`}
            ref={versesRef}
            onScroll={onVersesScroll}
          >
            {passage.verses.map((v) => (
              <p
                key={v.verse}
                data-verse={v.verse}
                ref={(el) => {
                  if (el) verseEls.current.set(v.verse, el);
                  else verseEls.current.delete(v.verse);
                }}
                className={highlightVerse === v.verse ? `${styles.verse} ${styles.verseActive}` : styles.verse}
              >
                <span className={styles.verseNum}>{v.verse}</span> {v.text}
              </p>
            ))}
          </div>
          <div className={`${styles.bar} ${styles.compact}`}>
            <button type="button" onClick={() => stepChapter(-1)}>
              Previous
            </button>
            <button type="button" onClick={() => stepChapter(1)}>
              Next
            </button>
            <button type="button" onClick={goUp}>
              Chapters
            </button>
            <button type="button" onClick={cycleTranslation}>
              {translation.toUpperCase()}
            </button>
            <button type="button" onClick={() => setView('books')}>
              Books
            </button>
          </div>
        </section>
      )}
    </div>
  );
}

function Brand({ compact }: { compact?: boolean }) {
  return (
    <header className={compact ? styles.brandCompact : styles.brand}>
      <span className={styles.mark} aria-hidden="true" />
      <span className={styles.wordmark}>Bible Desk</span>
    </header>
  );
}
