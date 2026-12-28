'use client';

import { useState, useEffect, useRef, useTransition, Suspense } from 'react';
import { useSearchParams } from 'next/navigation';
import { 
  BookOpen, 
  Volume2, 
  Sparkles, 
  Scale, 
  Copy, 
  ChevronLeft, 
  ChevronRight, 
  ExternalLink,
  Calendar,
  Sun,
  Bookmark,
  History,
  CheckCircle2,
  PanelLeftClose,
  PanelLeftOpen,
  PanelRightClose,
  PanelRightOpen,
  Maximize2,
  Minimize2,
  Columns2,
  Download,
  Printer,
} from 'lucide-react';
import QuickJumpModal from '@/components/QuickJumpModal/QuickJumpModal';
import OnboardingModal from '@/components/OnboardingModal/OnboardingModal';
import StudyGuideModal from '@/components/StudyGuideModal/StudyGuideModal';
import ConnectedKnowledgeDrawer from '@/components/ConnectedKnowledgeDrawer';
import DimensionPanel from '@/components/DimensionPanel/DimensionPanel';
import ProvenanceBadge from '@/components/ProvenanceBadge/ProvenanceBadge';
import ResearchAssistant from '@/components/ResearchAssistant/ResearchAssistant';
import { resolveConnectionsForVerse } from '@/lib/universalIndexer';
import { BIBLE_BOOKS, getBookChapters, getNextChapter, getPrevChapter, parseReference } from '@/lib/books';
import { READING_PLANS } from '@/lib/plansData';
import { TRANSLATIONS, isPublicTranslation, isStoredTranslation, type TranslationId, type BibleVerse, type BibleAnswer } from '@/types';
import { authHeaders, getAuthToken, getAuthUser, subscribeAuth } from '@/lib/client-auth';
import styles from './page.module.css';

const STUDY_TABS = [
  ['search', 'Search'],
  ['study', 'AI Study'],
  ['research', 'Research'],
  ['compare', 'Compare'],
  ['references', 'Cross-Refs'],
  ['notes', 'Notes'],
  ['connected', 'Connected'],
] as const;
type StudyTab = typeof STUDY_TABS[number][0];

// Moving focus must not activate a tool (particularly AI Study) until Enter or Space.
function navigateStudyTabs(event: React.KeyboardEvent<HTMLDivElement>) {
  const tabs = event.currentTarget.querySelectorAll<HTMLButtonElement>('[role="tab"]');
  const index = Array.from(tabs).findIndex(tab => tab === event.target);
  if (index < 0) return;
  let next: number;
  switch (event.key) {
    case 'ArrowLeft': next = (index + tabs.length - 1) % tabs.length; break;
    case 'ArrowRight': next = (index + 1) % tabs.length; break;
    case 'Home': next = 0; break;
    case 'End': next = tabs.length - 1; break;
    default: return;
  }
  event.preventDefault();
  tabs[next].focus();
}

function normalizeCanonicalBook(rawBook: string): string | null {
  const trimmed = rawBook.trim().replace(/^psalm$/i, 'Psalms');
  const match = BIBLE_BOOKS.find((b) => b.name.toLowerCase() === trimmed.toLowerCase());
  return match ? match.name : null;
}

interface LastReadPosition {
  book?: string;
  chapter?: number;
  translation?: TranslationId;
}

function parseLastReadPosition(raw: string | null): LastReadPosition | null {
  if (!raw) return null;
  try {
    const parsed = JSON.parse(raw) as Record<string, unknown>;
    if (!parsed || typeof parsed !== 'object') return null;

    const result: LastReadPosition = {};
    if (typeof parsed.book === 'string' && parsed.book.trim()) {
      const canonicalBook = normalizeCanonicalBook(parsed.book);
      if (canonicalBook) {
        result.book = canonicalBook;
      }
    }

    const chapterNum = Number(parsed.chapter);
    if (Number.isInteger(chapterNum) && chapterNum >= 1) {
      const targetBook = result.book ?? 'John';
      const maxCh = getBookChapters(targetBook);
      if (chapterNum <= maxCh) {
        result.chapter = chapterNum;
      }
    }

    if (typeof parsed.translation === 'string') {
      const normalizedTranslation = parsed.translation.trim().toLowerCase();
      if (isStoredTranslation(normalizedTranslation)) {
        result.translation = normalizedTranslation;
      }
    }

    return result;
  } catch {
    return null;
  }
}

function BibleReaderContent() {
  const searchParams = useSearchParams();
  const [isQuickJumpOpen, setIsQuickJumpOpen] = useState(false);
  // Each jump is distinct, even when the same saved verse is opened twice.
  const [verseJump, setVerseJump] = useState<{ verse: number } | null>(null);
  const appliedJump = useRef<typeof verseJump>(null);

  // Navigation states (default to ASV with WEB in parallel view)
  const [selectedBook, setSelectedBook] = useState('John');
  const [selectedChapter, setSelectedChapter] = useState(3);
  const [selectedTranslation, setSelectedTranslation] = useState<TranslationId>('asv');
  const [parallelMode, setParallelMode] = useState(false);
  const [translationB, setTranslationB] = useState<TranslationId>('web');

  // Content states
  const [verses, setVerses] = useState<BibleVerse[]>([]);
  const [versesB, setVersesB] = useState<BibleVerse[]>([]);
  const [loadingChapter, setLoadingChapter] = useState(true);
  const [chapterError, setChapterError] = useState<string | null>(null);

  // AI Study states
  const [selectedVerse, setSelectedVerse] = useState<BibleVerse | null>(null);
  const [activeTab, setActiveTab] = useState<StudyTab>('search');
  const [isKnowledgeDrawerOpen, setIsKnowledgeDrawerOpen] = useState(false);
  // AI Study states (B02: served by the gated /api/ask pipeline; rendered as a real BibleAnswer)
  const [studyAnswer, setStudyAnswer] = useState<BibleAnswer | null>(null);
  const [studyShareSlug, setStudyShareSlug] = useState<string | null>(null);
  const [loadingStudy, setLoadingStudy] = useState(false);
  const [studyError, setStudyError] = useState<string | null>(null);

  // e-Sword parity states
  const [searchQuery, setSearchQuery] = useState('');
  const [searchResults, setSearchResults] = useState<any[]>([]);
  const [searching, setSearching] = useState(false);
  const [searchError, setSearchError] = useState<string | null>(null);
  const [searchTotal, setSearchTotal] = useState(0);

  // Cross-references (B03: real TSK data via /api/bible/lexicon?reference=)
  interface CrossRefItem { reference: string; text: string; connectionReason: string; }
  const [crossRefs, setCrossRefs] = useState<CrossRefItem[]>([]);
  const [loadingRefs, setLoadingRefs] = useState(false);
  const [refsError, setRefsError] = useState<string | null>(null);

  // Strong's definition lookup (B03: real dictionary data via /api/bible/lexicon?strongs=)
  interface LexiconDefinition {
    number: string;
    lemma: string;
    translit: string;
    pronunciation?: string;
    derivation?: string;
    strongs_def: string;
    kjv_def: string;
  }
  const [strongsCode, setStrongsCode] = useState<string | null>(null);
  const [strongsDef, setStrongsDef] = useState<LexiconDefinition | null>(null);
  const [loadingStrongs, setLoadingStrongs] = useState(false);
  const [strongsError, setStrongsError] = useState<string | null>(null);

  // Default to calm single-pane central reading: left Hub collapsed & right Study drawer on demand
  const [showLeftHub, setShowLeftHub] = useState(false);
  const [showRightStudy, setShowRightStudy] = useState(false);
  const [isStudyExpanded, setIsStudyExpanded] = useState(false);
  const [isReaderMaximized, setIsReaderMaximized] = useState(false);

  // Focus management refs for mobile/on-demand Study & Hub drawers
  const hubTriggerRef = useRef<HTMLButtonElement>(null);
  const studyTriggerRef = useRef<HTMLButtonElement>(null);
  const lastHubTriggerRef = useRef<HTMLElement | null>(null);
  const lastStudyTriggerRef = useRef<HTMLElement | null>(null);
  const hubCloseBtnRef = useRef<HTMLButtonElement>(null);
  const studyCloseBtnRef = useRef<HTMLButtonElement>(null);
  const activeStudyTabRef = useRef<HTMLButtonElement>(null);

  function isCompactViewport() {
    if (typeof window === 'undefined') return false;
    return window.innerWidth <= 767 || (window.innerHeight <= 520 && window.innerWidth <= 932);
  }

  function openHubPanel(triggerEl?: HTMLElement | null) {
    lastHubTriggerRef.current = triggerEl ?? hubTriggerRef.current;
    if (isCompactViewport()) setShowRightStudy(false);
    setShowLeftHub(true);
    setIsReaderMaximized(false);
  }

  function closeHubPanel(restoreFocus = true) {
    setShowLeftHub(false);
    if (restoreFocus) {
      const target = lastHubTriggerRef.current ?? hubTriggerRef.current;
      requestAnimationFrame(() => target?.focus());
    }
  }

  function openStudyPanel(
    tab?: StudyTab,
    triggerEl?: HTMLElement | null,
  ) {
    lastStudyTriggerRef.current = triggerEl ?? studyTriggerRef.current;
    if (tab) setActiveTab(tab);
    if (isCompactViewport()) setShowLeftHub(false);
    setShowRightStudy(true);
    setIsReaderMaximized(false);
  }

  function closeStudyPanel(restoreFocus = true) {
    setShowRightStudy(false);
    if (restoreFocus) {
      const target = lastStudyTriggerRef.current ?? studyTriggerRef.current;
      requestAnimationFrame(() => target?.focus());
    }
  }

  useEffect(() => {
    if (!showRightStudy) return;
    const frame = requestAnimationFrame(() => {
      if (isCompactViewport()) studyCloseBtnRef.current?.focus();
      else activeStudyTabRef.current?.focus();
    });
    return () => cancelAnimationFrame(frame);
  }, [showRightStudy]);

  useEffect(() => {
    if (showLeftHub && isCompactViewport()) {
      requestAnimationFrame(() => hubCloseBtnRef.current?.focus());
    }
  }, [showLeftHub]);

  useEffect(() => {
    if (!showRightStudy && !showLeftHub) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key !== 'Escape') return;
      if (e.defaultPrevented) return;
      const inStudy = e.target instanceof Element && e.target.closest('#bibledesk-study-panel');
      if (showRightStudy && (isCompactViewport() || inStudy)) {
        e.preventDefault();
        closeStudyPanel(true);
      } else if (showLeftHub && isCompactViewport()) {
        e.preventDefault();
        closeHubPanel(true);
      }
    };
    document.addEventListener('keydown', onKeyDown);
    return () => document.removeEventListener('keydown', onKeyDown);
  }, [showRightStudy, showLeftHub]);

  function handleToggleReaderMaximized() {
    if (isReaderMaximized) {
      setIsReaderMaximized(false);
    } else {
      setIsReaderMaximized(true);
      setShowLeftHub(false);
      setShowRightStudy(false);
    }
  }

  const getDeskGridClass = () => {
    const base = styles.deskGrid;
    if (isReaderMaximized || (!showLeftHub && !showRightStudy)) {
      return `${base} ${styles.deskGridMaximized}`;
    }
    if (!showLeftHub && showRightStudy) {
      return `${base} ${isStudyExpanded ? styles.deskGridLeftCollapsedRightExpanded : styles.deskGridLeftCollapsed}`;
    }
    if (showLeftHub && !showRightStudy) {
      return `${base} ${styles.deskGridRightCollapsed}`;
    }
    if (isStudyExpanded) {
      return `${base} ${styles.deskGridRightExpanded}`;
    }
    return base;
  };

  // Always default to calm central single-pane reading across desktop, tablet, and mobile.
  // Both left Hub and right Study Guide drawer open explicitly on demand.
  useEffect(() => {
    setShowLeftHub(false);
    setShowRightStudy(false);
  }, []);

  // Sync URL query params — deep links (C02):
  //   ?book=John&chapter=3   -> navigate the reader (validated; invalid -> honest "not found")
  //   ?verse=16              -> target a verse after the chapter loads
  //   ?q=grace               -> seed the search input and run the search
  //   ?strongs=G2889         -> open the lexicon view for that code (B03 fetch path)
  // ...or auto-resume from localStorage when no navigation params were provided
  // Track whether localStorage last-read position has committed into React state
  // so the persistence effect never overwrites saved translation/book/chapter on mount.
  const [isPosHydrated, setIsPosHydrated] = useState(false);
  const heldPosition = useRef<LastReadPosition | null>(null);

  useEffect(() => {
    const bookParam = searchParams.get('book');
    const chapterParam = searchParams.get('chapter');
    const verseParam = searchParams.get('verse');

    // ?book=...&chapter=... — validate against local data before touching reader
    // state. Invalid values produce an honest "not found" error, never a
    // silent ignore or a crash.
    let navValid = true;
    if (bookParam) {
      const canonicalBook = normalizeCanonicalBook(bookParam);
      if (!canonicalBook) {
        navValid = false;
        setChapterError(`Book "${bookParam}" not found. Check the spelling and try again.`);
      } else if (chapterParam) {
        const ch = parseInt(chapterParam, 10);
        const maxCh = getBookChapters(canonicalBook);
        if (isNaN(ch) || ch < 1 || ch > maxCh) {
          navValid = false;
          setChapterError(`Chapter "${chapterParam}" not found in ${canonicalBook} (${maxCh} chapter${maxCh === 1 ? '' : 's'}).`);
        }
      }
      if (navValid && canonicalBook) {
        setSelectedBook(canonicalBook);
        if (chapterParam) setSelectedChapter(parseInt(chapterParam, 10));
      }
    } else if (chapterParam) {
      // Chapter without a book: validate against the currently selected book.
      const ch = parseInt(chapterParam, 10);
      const maxCh = getBookChapters(selectedBook);
      if (isNaN(ch) || ch < 1 || ch > maxCh) {
        navValid = false;
        setChapterError(`Chapter "${chapterParam}" not found in ${selectedBook} (${maxCh} chapter${maxCh === 1 ? '' : 's'}).`);
      } else {
        setSelectedChapter(ch);
      }
    }
    if (navValid && verseParam) {
      const v = parseInt(verseParam, 10);
      if (!isNaN(v) && v > 0) setVerseJump({ verse: v });
    }

    // Auto-resume from localStorage if no URL query param was provided
    if (!bookParam && !chapterParam) {
      try {
        const savedPos = parseLastReadPosition(localStorage.getItem('bibledesk_last_read_position'));
        if (savedPos) {
          if (savedPos.book) setSelectedBook(savedPos.book);
          if (savedPos.chapter) setSelectedChapter(savedPos.chapter);
          if (isPublicTranslation(savedPos.translation)) {
            setSelectedTranslation(savedPos.translation);
          } else if (savedPos.translation) {
            heldPosition.current = savedPos;
            setSelectedTranslation('asv');
            showToast('KJV is under review. Opening this passage in ASV.');
          }
        }
      } catch (e) {
        console.error('Failed to load last read position:', e);
      }
    }
    setIsPosHydrated(true);

    // ?q=... — seed the search input and run the search.
    const qParam = searchParams.get('q');
    if (qParam && qParam.trim()) {
      setActiveTab('search');
      void runSearch(qParam.trim());
    }

    // ?strongs=... — open the lexicon view for that code via B03's fetch path.
    const strongsParam = searchParams.get('strongs');
    if (strongsParam && strongsParam.trim()) {
      setActiveTab('connected');
      void openStrongsDefinition(strongsParam.trim());
    }

    // ?tour=1 — re-open onboarding setup wizard
    if (searchParams.get('tour') === '1') {
      setIsOnboardingOpen(true);
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [searchParams]);

  // Persist last read position to localStorage on book/chapter/translation change
  useEffect(() => {
    if (!isPosHydrated) return;
    // Keep a held edition's last position intact until the reader navigates or changes edition.
    const held = heldPosition.current;
    if (held && selectedBook === (held.book ?? 'John') &&
        selectedChapter === (held.chapter ?? 3) && selectedTranslation === 'asv') return;
    heldPosition.current = null;
    try {
      localStorage.setItem('bibledesk_last_read_position', JSON.stringify({
        book: selectedBook,
        chapter: selectedChapter,
        translation: selectedTranslation,
        updatedAt: new Date().toISOString()
      }));
    } catch (e) {
      console.error('Failed to save last read position:', e);
    }
  }, [isPosHydrated, selectedBook, selectedChapter, selectedTranslation]);

  // Translation comparison state
  const [comparedVerses, setComparedVerses] = useState<Array<{ translation: string; text: string }>>([]);
  const [loadingCompare, setLoadingCompare] = useState(false);

  // Personal notes state
  const [notes, setNotes] = useState('');

  // Highlights state (localStorage)
  const [highlights, setHighlights] = useState<Record<string, string>>({});

  // Web Speech TTS state
  const [isSpeaking, setIsSpeaking] = useState(false);
  const [speakingVerse, setSpeakingVerse] = useState<number | null>(null);

  // UI state
  const [toast, setToast] = useState<{ message: string; type: 'success' | 'error' } | null>(null);
  const readerScrollRef = useRef<HTMLDivElement>(null);
  const [, startTransition] = useTransition();

  // Left Study Hub state
  const [hubTab, setHubTab] = useState<'daily' | 'plans' | 'bookmarks' | 'history'>('daily');
  const [hubDaily, setHubDaily] = useState<any>(null);
  const [hubPlansProgress, setHubPlansProgress] = useState<Record<string, boolean>>({});

  // History tab state (A12: /history absorbed into the desk)
  interface HubHistoryAnswer { id: string; question: string; }
  const [hubHistory, setHubHistory] = useState<HubHistoryAnswer[]>([]);
  const [hubHistoryLoading, setHubHistoryLoading] = useState(false);
  const [hubHistoryError, setHubHistoryError] = useState<string | null>(null);

  // Export menu state (A12: Obsidian vault export)
  const [exportOpen, setExportOpen] = useState(false);
  const [exportingObsidian, setExportingObsidian] = useState(false);
  const [isOnboardingOpen, setIsOnboardingOpen] = useState(false);
  const [isStudyGuideOpen, setIsStudyGuideOpen] = useState(false);

  useEffect(() => {
    const handleOpenOnboarding = () => setIsOnboardingOpen(true);
    window.addEventListener('bibledesk:open-onboarding', handleOpenOnboarding);
    return () => window.removeEventListener('bibledesk:open-onboarding', handleOpenOnboarding);
  }, []);

  useEffect(() => {
    // Fetch daily devotional snippet
    fetch('/api/daily')
      .then(res => res.json())
      .then(data => { if (data.success) setHubDaily(data.dailyVerse); })
      .catch(() => {});

    // Fetch plans progress
    try {
      const saved = localStorage.getItem('bibledesk_reading_plans');
      if (saved) setHubPlansProgress(JSON.parse(saved));
    } catch {}

    // Hydrate saved verse highlights, migrating legacy Book-Chapter-Verse keys to Book:Chapter:Verse
    try {
      const rawHighlights = localStorage.getItem('bibledesk_verse_highlights');
      if (rawHighlights) {
        const parsed = JSON.parse(rawHighlights) as Record<string, string>;
        const validColors = new Set(['yellow', 'green', 'blue', 'red']);
        const normalized: Record<string, string> = {};
        let migrated = false;
        for (const [k, color] of Object.entries(parsed)) {
          if (!validColors.has(color)) continue;
          const canonMatch = k.match(/^(.+?):(\d+):(\d+)$/);
          const legacyMatch = !canonMatch ? k.match(/^(.+?)-(\d+)-(\d+)$/) : null;
          const match = canonMatch || legacyMatch;
          if (!match) continue;
          const bookNorm = match[1].trim().replace(/^psalm$/i, 'Psalms');
          const key = `${bookNorm}:${match[2]}:${match[3]}`;
          if (key !== k) migrated = true;
          normalized[key] = color;
        }
        setHighlights(normalized);
        if (migrated) {
          localStorage.setItem('bibledesk_verse_highlights', JSON.stringify(normalized));
        }
      }
    } catch (e) {
      console.error('Failed to hydrate highlights from localStorage:', e);
    }
  }, []);

  // A12: lazy-load recent study history when the History hub tab opens
  useEffect(() => {
    if (hubTab !== 'history' || hubHistory.length > 0 || hubHistoryLoading) return;
    setHubHistoryLoading(true);
    setHubHistoryError(null);
    fetch('/api/history?page=1&limit=8')
      .then(res => res.json())
      .then(data => { setHubHistory(data.answers ?? []); })
      .catch(() => setHubHistoryError('Could not load history.'))
      .finally(() => setHubHistoryLoading(false));
  }, [hubTab, hubHistory.length, hubHistoryLoading]);

  const handleSetHighlight = (vKey: string, color: string | null) => {
    setHighlights((prev) => {
      const next = { ...prev };
      if (!color) {
        delete next[vKey];
      } else {
        next[vKey] = color;
      }
      try {
        localStorage.setItem('bibledesk_verse_highlights', JSON.stringify(next));
      } catch (e) {
        console.error('Failed to save highlight to localStorage', e);
      }
      return next;
    });
  };

  const handlePlayChapterAudio = () => {
    if (typeof window === 'undefined' || !('speechSynthesis' in window)) {
      setToast({ message: 'Text-to-Speech is not supported in this browser.', type: 'error' });
      return;
    }

    if (isSpeaking) {
      window.speechSynthesis.cancel();
      setIsSpeaking(false);
      setSpeakingVerse(null);
      return;
    }

    if (!verses.length) return;

    const fullText = verses.map((v) => `${v.verse}. ${v.text}`).join(' ');
    const utterance = new SpeechSynthesisUtterance(`${selectedBook} chapter ${selectedChapter}. ${fullText}`);
    utterance.rate = 0.95;

    utterance.onstart = () => setIsSpeaking(true);
    utterance.onend = () => {
      setIsSpeaking(false);
      setSpeakingVerse(null);
    };
    utterance.onerror = () => {
      setIsSpeaking(false);
      setSpeakingVerse(null);
    };

    window.speechSynthesis.speak(utterance);
  };

  const handlePlaySingleVerseAudio = (v: BibleVerse) => {
    if (typeof window === 'undefined' || !('speechSynthesis' in window)) {
      setToast({ message: 'Text-to-Speech is not supported in this browser.', type: 'error' });
      return;
    }
    window.speechSynthesis.cancel();
    const vBook = v.book_name || selectedBook;
    const vChapter = v.chapter || selectedChapter;
    const utterance = new SpeechSynthesisUtterance(`${vBook} ${vChapter} verse ${v.verse}. ${v.text}`);
    utterance.rate = 0.95;
    setSpeakingVerse(v.verse);

    utterance.onend = () => setSpeakingVerse(null);
    utterance.onerror = () => setSpeakingVerse(null);

    window.speechSynthesis.speak(utterance);
  };

  // 1. Fetch Chapter Verses (support parallel loading)
  useEffect(() => {
    let active = true;
    async function fetchChapter() {
      setLoadingChapter(true);
      setChapterError(null);
      try {
        const urlA = `/api/bible/chapter?book=${encodeURIComponent(selectedBook)}&chapter=${selectedChapter}&translation=${selectedTranslation}`;
        const urlB = `/api/bible/chapter?book=${encodeURIComponent(selectedBook)}&chapter=${selectedChapter}&translation=${translationB}`;

        const promises = [fetch(urlA)];
        if (parallelMode) {
          promises.push(fetch(urlB));
        }

        const responses = await Promise.all(promises);
        const dataA = await responses[0].json();
        const dataB = responses[1] ? await responses[1].json() : null;

        if (!active) return;

        if (!responses[0].ok || !dataA.success) {
          setChapterError(dataA.error || 'Failed to load chapter.');
          setVerses([]);
          setVersesB([]);
        } else {
          setVerses(dataA.passage.verses);
          if (dataB && dataB.success) {
            setVersesB(dataB.passage.verses);
          } else {
            setVersesB([]);
          }

          // Auto select target or first verse
          if (dataA.passage.verses.length > 0) {
            // Clearing a state dependency here would fetch again and select verse 1.
            const pendingVerseTarget = verseJump !== appliedJump.current ? verseJump?.verse : undefined;
            appliedJump.current = verseJump;
            const targetVerse = pendingVerseTarget
              ? dataA.passage.verses.find((x: BibleVerse) => x.verse === pendingVerseTarget) || dataA.passage.verses[0]
              : dataA.passage.verses[0];
            setSelectedVerse(targetVerse);

            // Scroll to the targeted verse if page loaded in dynamic search context
            if (pendingVerseTarget) {
              setTimeout(() => {
                const element = document.getElementById(`verse-${pendingVerseTarget}`);
                if (element && readerScrollRef.current) {
                  element.scrollIntoView({ behavior: 'smooth', block: 'center' });
                }
              }, 150);
            }
          }
        }
      } catch (err) {
        console.error('[bible] chapter fetch error:', err);
        if (active) {
          setChapterError('Connection error. Could not fetch chapter data.');
        }
      } finally {
        if (active) setLoadingChapter(false);
      }
    }

    fetchChapter();
    return () => {
      active = false;
    };
  }, [selectedBook, selectedChapter, selectedTranslation, translationB, parallelMode, verseJump]);

  // 2. Fetch AI Study Data for the selected verse — B02:
  // only fire while the Study tab is visible, and use the gated /api/ask
  // pipeline. Clicking verses with any other tab open makes ZERO AI calls.
  useEffect(() => {
    if (!selectedVerse || activeTab !== 'study') return;
    const verse = selectedVerse;

    let active = true;
    async function fetchStudy() {
      setLoadingStudy(true);
      setStudyError(null);
      setStudyAnswer(null);
      setStudyShareSlug(null);
      try {
        const userGeminiKey = typeof window !== 'undefined' ? localStorage.getItem('bibledesk_gemini_key') : null;
        const userMuseKey = typeof window !== 'undefined' ? localStorage.getItem('bibledesk_muse_key') : null;
        const headers: Record<string, string> = { 'Content-Type': 'application/json' };
        const token = getAuthToken();
        if (token) {
          headers.Authorization = `Bearer ${token}`;
        }
        if (userGeminiKey) {
          headers['x-gemini-api-key'] = userGeminiKey;
        }
        if (userMuseKey) {
          headers['x-muse-api-key'] = userMuseKey;
        }

        const reference = `${verse.book_name || selectedBook} ${verse.chapter || selectedChapter}:${verse.verse}`;
        const question = `Study guide for ${reference} (${selectedTranslation.toUpperCase()}): explain its meaning, historical context, key original-language insights, theological significance, and practical application. Do not assign a Greek or Hebrew lemma unless it is supported by cited source data.`;

        const res = await fetch('/api/ask', {
          method: 'POST',
          headers,
          body: JSON.stringify({
            question,
            translation: selectedTranslation,
          }),
        });
        const data = await res.json();

        if (!active) return;

        if (!res.ok || !data.success || !data.answer) {
          setStudyError(data.error || 'Study content unavailable right now.');
          setStudyAnswer(null);
          setStudyShareSlug(null);
        } else {
          setStudyAnswer(data.answer);
          setStudyShareSlug(data.shareSlug ?? null);
        }
      } catch (err) {
        console.error('[bible] study fetch error:', err);
        if (active) {
          setStudyError('Study content unavailable right now.');
          setStudyAnswer(null);
          setStudyShareSlug(null);
        }
      } finally {
        if (active) setLoadingStudy(false);
      }
    }

    fetchStudy();
    return () => {
      active = false;
    };
  }, [selectedVerse, selectedBook, selectedChapter, selectedTranslation, activeTab]);

  // 2b. Fetch TSK cross-references for the References tab (B03). Only fires
  // while the References tab is visible; uses the real local lexicon route.
  useEffect(() => {
    if (!selectedVerse || activeTab !== 'references') return;
    const verse = selectedVerse;

    let active = true;
    async function fetchRefs() {
      setLoadingRefs(true);
      setRefsError(null);
      setCrossRefs([]);
      try {
        const reference = `${verse.book_name || selectedBook} ${verse.chapter || selectedChapter}:${verse.verse}`;
        // 1. Query stored PostgreSQL database cross-references first
        const dbRes = await fetch(`/api/cross-references?reference=${encodeURIComponent(reference)}`);
        if (dbRes.ok) {
          const dbData = await dbRes.json();
          if (dbData.success && Array.isArray(dbData.crossReferences) && dbData.crossReferences.length > 0) {
            if (!active) return;
            setCrossRefs(dbData.crossReferences.map((r: any) => ({
              reference: r.target_reference,
              text: r.target_text || '',
              connectionReason: r.connection_type || 'Thematic Cross-Reference',
            })));
            return;
          }
        }

        // 2. Fallback to TSK cross-reference engine if DB has no stored entries
        const res = await fetch(`/api/bible/lexicon?reference=${encodeURIComponent(reference)}`);
        const data = await res.json();

        if (!active) return;

        if (!res.ok || !data.success) {
          setRefsError('Cross-references unavailable right now.');
          setCrossRefs([]);
        } else {
          // The engine returns what TSK has for this verse (truncated at 15 upstream) — display it as-is.
          setCrossRefs(data.crossReferences ?? []);
        }
      } catch (err) {
        console.error('[bible] cross-refs fetch error:', err);
        if (active) {
          setRefsError('Cross-references unavailable right now.');
          setCrossRefs([]);
        }
      } finally {
        if (active) setLoadingRefs(false);
      }
    }

    fetchRefs();
    return () => {
      active = false;
    };
  }, [selectedVerse, selectedBook, selectedChapter, activeTab]);

  // 3. Fetch Comparison Translations
  useEffect(() => {
    if (!selectedVerse || activeTab !== 'compare') return;
    const verse = selectedVerse;

    let active = true;
    async function fetchComparison() {
      setLoadingCompare(true);
      try {
        const vBook = verse.book_name || selectedBook;
        const vChapter = verse.chapter || selectedChapter;
        const promises = TRANSLATIONS.map(async (t) => {
          const res = await fetch(`/api/bible/chapter?book=${encodeURIComponent(vBook)}&chapter=${vChapter}&translation=${t.id}`);
          if (!res.ok) return { translation: t.name, text: 'Unavailable' };
          const data = await res.json();
          const targetVerse = data.passage?.verses?.find((v: BibleVerse) => v.verse === verse.verse);
          return {
            translation: t.name,
            text: targetVerse?.text?.trim() || 'Verse not found in this translation.',
          };
        });

        const results = await Promise.all(promises);
        if (active) {
          setComparedVerses(results);
        }
      } catch (err) {
        console.error('[bible] compare fetch error:', err);
        if (active) {
          showToast('Failed to load other translations.', 'error');
        }
      } finally {
        if (active) setLoadingCompare(false);
      }
    }

    fetchComparison();
    return () => {
      active = false;
    };
  }, [selectedVerse, selectedBook, selectedChapter, activeTab]);

  // User authentication state
  const [currentUser, setCurrentUser] = useState<any>(null);

  useEffect(() => {
    function checkUser() {
      const sessionUser = getAuthUser();
      setCurrentUser(sessionUser);
    }
    checkUser();
    return subscribeAuth(checkUser);
  }, []);

  const hasCloudSync = Boolean(currentUser) || process.env.NEXT_PUBLIC_SELF_HOSTED === 'true';
  const noteSaveTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  // 4. Load Personal Notes (Local + Cloud Sync for signed-in / self-hosted users only)
  useEffect(() => {
    if (!selectedVerse) return;
    const vBook = selectedVerse.book_name || selectedBook;
    const vChapter = selectedVerse.chapter || selectedChapter;
    const key = `biblenote:${vBook}:${vChapter}:${selectedVerse.verse}`;
    const savedNote = localStorage.getItem(key) || '';
    setNotes(savedNote);

    if (!hasCloudSync) return;

    const ref = `${vBook} ${vChapter}:${selectedVerse.verse}`;

    // Load from PostgreSQL database when cloud sync is active
    fetch(`/api/notes?reference=${encodeURIComponent(ref)}`, { headers: authHeaders() })
      .then((res) => (res.ok ? res.json() : null))
      .then((data) => {
        if (data?.success && Array.isArray(data.notes) && data.notes.length > 0) {
          const dbNote = data.notes[0].content;
          setNotes(dbNote);
          localStorage.setItem(key, dbNote);
        }
      })
      .catch((err) => console.warn('[notes] Database load failed:', err));

  }, [selectedVerse, selectedBook, selectedChapter, currentUser, hasCloudSync]);

  // 5. Save Note Helper (Local + Debounced Database Upsert & Delete)
  const handleSaveNote = (val: string) => {
    if (!selectedVerse) return;
    setNotes(val);
    const vBook = selectedVerse.book_name || selectedBook;
    const vChapter = selectedVerse.chapter || selectedChapter;
    const key = `biblenote:${vBook}:${vChapter}:${selectedVerse.verse}`;
    const ref = `${vBook} ${vChapter}:${selectedVerse.verse}`;

    // Always update local cache immediately for instant offline responsiveness (Rule 8: Local-first)
    if (val.trim()) {
      localStorage.setItem(key, val);
    } else {
      localStorage.removeItem(key);
    }

    if (!hasCloudSync) return;

    if (noteSaveTimerRef.current) {
      clearTimeout(noteSaveTimerRef.current);
    }

    noteSaveTimerRef.current = setTimeout(() => {
      if (val.trim()) {
        fetch('/api/notes', {
          method: 'POST',
          headers: { 'Content-Type': 'application/json', ...authHeaders() },
          body: JSON.stringify({
            verseRef: ref,
            reference: ref,
            title: `Notes on ${ref}`,
            content: val.trim(),
          }),
        }).catch((err) => console.warn('[notes] Database sync failed:', err));
      } else {
        fetch(`/api/notes?reference=${encodeURIComponent(ref)}`, {
          method: 'DELETE',
          headers: authHeaders(),
        }).catch((err) => console.warn('[notes] Database delete failed:', err));
      }
    }, 450);
  };

  // Toast helper
  function showToast(message: string, type: 'success' | 'error' = 'success') {
    setToast({ message, type });
    setTimeout(() => setToast(null), 3000);
  }

  // Copy verse helper
  const handleCopyVerse = (v: BibleVerse) => {
    const vBook = v.book_name || selectedBook;
    const vChapter = v.chapter || selectedChapter;
    const formatted = `"${v.text.trim()}" — ${vBook} ${vChapter}:${v.verse} (${selectedTranslation.toUpperCase()})`;
    navigator.clipboard.writeText(formatted)
      .then(() => showToast('Verse copied to clipboard!'))
      .catch(() => showToast('Failed to copy text.', 'error'));
  };

  // Export personal study notes and knowledge graph as an Obsidian-ready zip.
  const handleExportObsidian = async () => {
    setExportingObsidian(true);
    try {
      const token = getAuthToken();
      const headers: Record<string, string> = {};
      if (token) {
        headers['Authorization'] = `Bearer ${token}`;
      }

      const res = await fetch('/api/export/obsidian', { headers });
      if (!res.ok) {
        const data = await res.json().catch(() => null);
        if (res.status === 401) {
          showToast('Please sign in to export your study vault.', 'error');
        } else {
          showToast(data?.error || 'Obsidian export failed.', 'error');
        }
        return;
      }
      const blob = await res.blob();
      const url = URL.createObjectURL(blob);
      const a = document.createElement('a');
      a.href = url;
      a.download = `bibledesk-vault-${new Date().toISOString().slice(0, 10)}.zip`;
      document.body.appendChild(a);
      a.click();
      a.remove();
      URL.revokeObjectURL(url);
      showToast('Obsidian study vault downloaded successfully!');
    } catch {
      showToast('Obsidian export failed.', 'error');
    } finally {
      setExportingObsidian(false);
      setExportOpen(false);
    }
  };

  // Chapter navigation handlers
  const handleNext = () => {
    const next = getNextChapter(selectedBook, selectedChapter);
    if (next) {
      startTransition(() => {
        setSelectedBook(next.book);
        setSelectedChapter(next.chapter);
        if (readerScrollRef.current) {
          readerScrollRef.current.scrollTop = 0;
        }
      });
    } else {
      showToast('You are at the end of the Bible.');
    }
  };

  const handlePrev = () => {
    const prev = getPrevChapter(selectedBook, selectedChapter);
    if (prev) {
      startTransition(() => {
        setSelectedBook(prev.book);
        setSelectedChapter(prev.chapter);
        if (readerScrollRef.current) {
          readerScrollRef.current.scrollTop = 0;
        }
      });
    } else {
      showToast('You are at the beginning of the Bible.');
    }
  };

  // Concordance Search Handlers
  const runSearch = async (query: string) => {
    const q = query.trim();
    if (!q) return;

    setSearchQuery(q);
    setSearching(true);
    setSearchError(null);
    try {
      const res = await fetch(`/api/bible/search?query=${encodeURIComponent(q)}&translation=${selectedTranslation}`);
      const data = await res.json();
      if (data.success) {
        setSearchResults(data.results);
        setSearchTotal(data.total);
      } else {
        setSearchError(data.error || 'Search query failed.');
        setSearchResults([]);
        setSearchTotal(0);
      }
    } catch (err) {
      console.error('[bible] search query error:', err);
      setSearchError('Search request timed out or failed.');
      setSearchResults([]);
      setSearchTotal(0);
    } finally {
      setSearching(false);
    }
  };

  const handleSearchSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    await runSearch(searchQuery);
  };

  const handleNavigateFromSearch = (res: any) => {
    const canonicalBook = normalizeCanonicalBook(String(res.book)) ?? res.book;
    startTransition(() => {
      setVerseJump({ verse: res.verse });
      setSelectedBook(canonicalBook);
      setSelectedChapter(res.chapter);
      // Auto switch to study tab when navigating to target verse
      setActiveTab('study');
    });
  };

  // Jump to cross reference handler
  const handleJumpToReference = (refStr: string) => {
    // Parse reference string like "Romans 5:8" or "1 John 3:16" or "Matthew 1:1"
    const match = refStr.match(/^((?:\d\s+)?[A-Za-z\s]+?)\s+(\d+):(\d+)/);
    if (match) {
      const canonicalBook = normalizeCanonicalBook(match[1]);
      const chapterNum = parseInt(match[2], 10);
      const verseNum = parseInt(match[3], 10);

      // Verify book exists
      if (canonicalBook) {
        startTransition(() => {
          setVerseJump({ verse: verseNum });
          setSelectedBook(canonicalBook);
          setSelectedChapter(chapterNum);
          setActiveTab('study');
        });
      } else {
        showToast(`Could not navigate to "${refStr}"`, 'error');
      }
    }
  };

  // B03: fetch a real Strong's definition from the local lexicon route when a
  // Strong's chip is clicked. Chips carry real codes (curated map); the
  // definition card below shows the dictionary data with a Dictionary badge.
  async function openStrongsDefinition(code: string) {
    setStrongsCode(code);
    setStrongsDef(null);
    setStrongsError(null);
    setLoadingStrongs(true);
    try {
      const res = await fetch(`/api/bible/lexicon?strongs=${encodeURIComponent(code)}`);
      const data = await res.json();
      if (!res.ok || !data.success || !data.definition) {
        setStrongsError(data.error || 'Definition unavailable right now.');
        setStrongsDef(null);
      } else {
        setStrongsDef(data.definition);
      }
    } catch (err) {
      console.error('[bible] strongs fetch error:', err);
      setStrongsError('Definition unavailable right now.');
      setStrongsDef(null);
    } finally {
      setLoadingStrongs(false);
    }
  }

  // Render translation text without pretending it has word-level Strong's tags.
  const renderInteractiveVerseText = (v: BibleVerse) => {
    return v.text;
  };

  // Trigger custom event once chapter finishes loading
  useEffect(() => {
    if (!loadingChapter && verses.length > 0) {
      document.dispatchEvent(new CustomEvent('bibledesk:chapter-loaded'));
    }
  }, [loadingChapter, verses]);

  const maxChapters = getBookChapters(selectedBook);

  return (
    <>


      {toast && (
        <div className={`${styles.toast} ${toast.type === 'error' ? styles.toastError : styles.toastSuccess}`} role="alert">
          {toast.message}
        </div>
      )}

      <main className={styles.mainContainer}>
        {/* Navigation Selector Bar */}
        <div className={`${styles.selectorBar} glass-card`}>
          <div className={styles.selectors}>
            <div className={styles.selectGroup}>
              <label htmlFor="book-select" className={styles.selectLabel}>Book</label>
              <select
                id="book-select"
                value={selectedBook}
                onChange={(e) => {
                  setSelectedBook(e.target.value);
                  setSelectedChapter(1);
                }}
                className={styles.select}
              >
                {BIBLE_BOOKS.map((b) => (
                  <option key={b.name} value={b.name}>{b.name}</option>
                ))}
              </select>
            </div>

            <div className={styles.selectGroup}>
              <label htmlFor="chapter-select" className={styles.selectLabel}>Chapter</label>
              <select
                id="chapter-select"
                value={selectedChapter}
                onChange={(e) => setSelectedChapter(Number(e.target.value))}
                className={styles.select}
              >
                {Array.from({ length: maxChapters }, (_, i) => i + 1).map((ch) => (
                  <option key={ch} value={ch}>{ch}</option>
                ))}
              </select>
            </div>

            <div className={styles.selectGroup}>
              <label htmlFor="translation-select" className={styles.selectLabel}>Translation</label>
              <select
                id="translation-select"
                value={selectedTranslation}
                onChange={(e) => setSelectedTranslation(e.target.value as TranslationId)}
                className={styles.select}
              >
                {TRANSLATIONS.map((t) => (
                  <option key={t.id} value={t.id}>{t.id.toUpperCase()} - {t.name}</option>
                ))}
              </select>
            </div>

            <div className={styles.checkboxGroup}>
              <input
                type="checkbox"
                id="parallel-toggle"
                checked={parallelMode}
                onChange={(e) => setParallelMode(e.target.checked)}
                className={styles.checkbox}
              />
              <label htmlFor="parallel-toggle" className={styles.checkboxLabel}>Parallel View</label>
            </div>

            {parallelMode && (
              <div className={styles.selectGroup}>
                <label htmlFor="translation-b-select" className={styles.selectLabel}>Translation B</label>
                <select
                  id="translation-b-select"
                  value={translationB}
                  onChange={(e) => setTranslationB(e.target.value as TranslationId)}
                  className={styles.select}
                >
                  {TRANSLATIONS.map((t) => (
                    <option key={t.id} value={t.id}>{t.id.toUpperCase()} - {t.name}</option>
                  ))}
                </select>
              </div>
            )}
          </div>

          <div className={styles.navButtons}>
            {/* Export menu (A12: Obsidian vault export) */}
            <div style={{ position: 'relative' }}>
              <button
                onClick={() => setExportOpen((o) => !o)}
                className={styles.navBtn}
                aria-haspopup="menu"
                aria-expanded={exportOpen}
                title="Export study data"
              >
                <Download size={15} style={{ marginRight: '6px', verticalAlign: 'middle' }} />
                Export
              </button>
              {exportOpen && (
                <div
                  role="menu"
                  style={{
                    position: 'absolute',
                    right: 0,
                    top: 'calc(100% + 6px)',
                    zIndex: 50,
                    minWidth: '240px',
                    background: 'var(--navy-900)',
                    border: '1px solid rgba(181, 132, 20, 0.3)',
                    borderRadius: '8px',
                    padding: '4px',
                    boxShadow: '0 8px 24px rgba(0, 0, 0, 0.35)',
                  }}
                >
                  <button
                    role="menuitem"
                    onClick={handleExportObsidian}
                    className={styles.actionBtn}
                    style={{ width: '100%', justifyContent: 'flex-start', padding: '8px 10px' }}
                    disabled={exportingObsidian}
                  >
                    <Download size={13} style={{ marginRight: '6px', verticalAlign: 'middle' }} />
                    {exportingObsidian ? 'Exporting…' : 'Export Obsidian vault (.zip)'}
                  </button>
                  <p style={{ fontSize: '0.72rem', color: 'var(--text-muted)', padding: '4px 10px', margin: 0 }}>
                    Knowledge graph and personal study notes exported as Obsidian-ready Markdown (.zip).
                  </p>
                </div>
              )}
            </div>

            {/* Panel Layout / Expand Controls */}
            <div className={styles.panelControlGroup} role="toolbar" aria-label="Panel layout controls">
              <button
                ref={hubTriggerRef}
                onClick={(e) => (showLeftHub ? closeHubPanel(true) : openHubPanel(e.currentTarget))}
                className={`${styles.panelToggleBtn} ${showLeftHub ? styles.panelToggleBtnActive : ''}`}
                title={showLeftHub ? "Collapse Left Hub" : "Show Left Hub (Daily, Plans, Bookmarks)"}
                aria-label="Toggle Left Panel"
                aria-expanded={showLeftHub}
                aria-controls="bibledesk-hub-panel"
              >
                {showLeftHub ? <PanelLeftClose size={15} /> : <PanelLeftOpen size={15} />}
                <span style={{ fontSize: '0.75rem' }}>Hub</span>
              </button>

              <button
                onClick={handleToggleReaderMaximized}
                className={`${styles.panelToggleBtn} ${isReaderMaximized ? styles.panelToggleBtnActive : ''}`}
                title={isReaderMaximized ? "Exit Distraction-Free Reading" : "Maximize Reader (Distraction-Free Focus)"}
                aria-label="Toggle Fullscreen Reading Mode"
              >
                {isReaderMaximized ? <Minimize2 size={15} /> : <Maximize2 size={15} />}
                <span style={{ fontSize: '0.75rem' }}>Focus</span>
              </button>

              <button
                ref={studyTriggerRef}
                onClick={(e) => (showRightStudy ? closeStudyPanel(true) : openStudyPanel(undefined, e.currentTarget))}
                className={`${styles.panelToggleBtn} ${showRightStudy ? styles.panelToggleBtnActive : ''}`}
                title={showRightStudy ? "Collapse Study Panel" : "Show Study Panel (AI, Strong's, Search)"}
                aria-label="Toggle Study Panel"
                aria-expanded={showRightStudy}
                aria-controls="bibledesk-study-panel"
              >
                {showRightStudy ? <PanelRightClose size={15} /> : <PanelRightOpen size={15} />}
                <span style={{ fontSize: '0.75rem' }}>Study</span>
              </button>
              <a href="/feedback" target="_blank" rel="noopener noreferrer"
                className={styles.panelToggleBtn} style={{ fontSize: '0.75rem', textDecoration: 'none' }}
                aria-label="Help: Feedback (opens in a new tab)" title="Help: Feedback (opens in a new tab)">
                Feedback
              </a>
            </div>

            <button
              onClick={() => setIsQuickJumpOpen(true)}
              className={styles.readerJumpBtn}
              title="Jump to book, chapter, or verse (Ctrl+K)"
            >
              <BookOpen size={15} style={{ marginRight: '6px', verticalAlign: 'middle' }} />
              Jump / Browse...
            </button>
            <button onClick={handlePrev} className={styles.navBtn} aria-label="Previous Chapter">
              <ChevronLeft size={16} style={{ marginRight: '2px', verticalAlign: 'middle' }} />
              Prev
            </button>
            <button onClick={handleNext} className={styles.navBtn} aria-label="Next Chapter">
              Next
              <ChevronRight size={16} style={{ marginLeft: '2px', verticalAlign: 'middle' }} />
            </button>
          </div>
        </div>

        {/* 3-Column Centralized Study Desk */}
        <div className={getDeskGridClass()}>
          {(showLeftHub || showRightStudy) && (
            <div
              className={styles.mobileSheetBackdrop}
              aria-hidden="true"
              onClick={() => {
                if (showRightStudy) closeStudyPanel(true);
                else if (showLeftHub) closeHubPanel(true);
              }}
            />
          )}
          
          {/* Left Column: Study Hub (Daily, Reading Plans, Bookmarks) */}
          {showLeftHub && (
          <div id="bibledesk-hub-panel" className={styles.leftHubPanel} role="region" aria-label="Study Hub">
            <div className={styles.mobileSheetHeader}>
              <span className={styles.mobileSheetHandle} aria-hidden="true" />
              <span className={styles.mobileSheetTitle}>Study Hub</span>
              <button
                ref={hubCloseBtnRef}
                type="button"
                className={styles.mobileSheetCloseBtn}
                onClick={() => closeHubPanel(true)}
                aria-label="Close Study Hub"
              >
                Close
              </button>
            </div>
            <div className={styles.hubNavHeader}>
              <button
                className={`${styles.hubTabBtn} ${hubTab === 'daily' ? styles.hubTabBtnActive : ''}`}
                onClick={() => setHubTab('daily')}
              >
                <Sun size={13} />
                <span>Daily</span>
              </button>
              <button
                className={`${styles.hubTabBtn} ${hubTab === 'plans' ? styles.hubTabBtnActive : ''}`}
                onClick={() => setHubTab('plans')}
              >
                <Calendar size={13} />
                <span>Plans</span>
              </button>
              <button
                className={`${styles.hubTabBtn} ${hubTab === 'bookmarks' ? styles.hubTabBtnActive : ''}`}
                onClick={() => setHubTab('bookmarks')}
              >
                <Bookmark size={13} />
                <span>Saved</span>
              </button>
              <button
                className={`${styles.hubTabBtn} ${hubTab === 'history' ? styles.hubTabBtnActive : ''}`}
                onClick={() => setHubTab('history')}
              >
                <History size={13} />
                <span>History</span>
              </button>
              <button
                className={styles.panelCloseBtn}
                onClick={() => closeHubPanel(true)}
                title="Collapse Left Hub"
                aria-label="Collapse Left Hub"
              >
                <PanelLeftClose size={13} />
              </button>
            </div>

            <div className={styles.hubContent}>
              {hubTab === 'daily' && (
                <div>
                  <div className={styles.hubSectionTitle}>Today&apos;s Devotional</div>
                  {hubDaily ? (
                    <div className={styles.hubDailyCard}>
                      <p className={`${styles.hubDailyQuote} text-serif`}>&ldquo;{hubDaily.text}&rdquo;</p>
                      <span className={styles.hubDailyRef}>— {hubDaily.reference} ({hubDaily.translation})</span>
                      <button
                        onClick={() => {
                          const parsed = parseReference(hubDaily.reference);
                          if (parsed) {
                            const canonicalBook = normalizeCanonicalBook(parsed.book);
                            if (canonicalBook) {
                              setSelectedBook(canonicalBook);
                              setSelectedChapter(parsed.chapter);
                              if (parsed.startVerse) setVerseJump({ verse: parsed.startVerse });
                            }
                          }
                        }}
                        className={styles.actionBtn}
                        style={{ marginTop: '0.5rem', alignSelf: 'flex-start' }}
                      >
                        Read in Reader →
                      </button>
                    </div>
                  ) : (
                    <div className="skeleton" style={{ height: '80px' }} />
                  )}
                </div>
              )}

              {hubTab === 'plans' && (
                <div>
                  <div className={styles.hubSectionTitle}>Active Reading Schedule</div>
                  <div className={styles.hubPlansList}>
                    {READING_PLANS[0].days.slice(0, 7).map((d) => {
                      const isDone = Boolean(hubPlansProgress[`${READING_PLANS[0].id}-day-${d.day}`]);
                      const firstPassage = d.passages[0] || 'John 1';
                      return (
                        <div
                          key={d.day}
                          className={styles.hubPlanItem}
                          onClick={() => {
                            const parsed = parseReference(firstPassage);
                            if (parsed) {
                              const canonicalBook = normalizeCanonicalBook(parsed.book);
                              if (canonicalBook) {
                                setSelectedBook(canonicalBook);
                                setSelectedChapter(parsed.chapter);
                                if (parsed.startVerse) setVerseJump({ verse: parsed.startVerse });
                              }
                            }
                          }}
                        >
                          <span>Day {d.day}: {firstPassage}</span>
                          {isDone ? <CheckCircle2 size={13} style={{ color: 'var(--dim-theological)' }} /> : <span style={{ color: 'var(--text-muted)' }}>→</span>}
                        </div>
                      );
                    })}
                  </div>
                </div>
              )}

              {hubTab === 'bookmarks' && (
                <div>
                  <div className={styles.hubSectionTitle}>Recent Verse Highlights</div>
                  {Object.keys(highlights).length > 0 ? (
                    <div className={styles.hubPlansList}>
                      {Object.entries(highlights).slice(0, 8).map(([key, color]) => {
                        const parts = key.includes(':') ? key.split(':') : key.split('-');
                        const rawBook = (parts[0] || '').trim();
                        const bookName = normalizeCanonicalBook(rawBook) || rawBook.replace(/^psalm$/i, 'Psalms');
                        const chapNum = parseInt(parts[1] || '1', 10);
                        const verseNum = parseInt(parts[2] || '1', 10);
                        const refStr = `${bookName} ${chapNum}:${verseNum}`;
                        return (
                          <div
                            key={key}
                            className={styles.hubPlanItem}
                            onClick={() => {
                              setSelectedBook(bookName);
                              setSelectedChapter(chapNum);
                              setVerseJump({ verse: verseNum });
                            }}
                          >
                            <span>{refStr}</span>
                            <span style={{ width: '8px', height: '8px', borderRadius: '50%', backgroundColor: color }} />
                          </div>
                        );
                      })}
                    </div>
                  ) : (
                    <p style={{ fontSize: '0.8rem', color: 'var(--text-muted)' }}>No verse highlights saved yet.</p>
                  )}
                </div>
              )}

              {hubTab === 'history' && (
                <div>
                  <div className={styles.hubSectionTitle}>Recent Study History</div>
                  {hubHistoryLoading ? (
                    <div className="skeleton" style={{ height: '60px' }} />
                  ) : hubHistoryError ? (
                    <p style={{ fontSize: '0.8rem', color: 'var(--text-muted)' }}>{hubHistoryError}</p>
                  ) : hubHistory.length > 0 ? (
                    <div className={styles.hubPlansList}>
                      {hubHistory.map((a) => (
                        <a
                          key={a.id}
                          href={`/share/${a.id.slice(0, 8)}`}
                          className={styles.hubPlanItem}
                          style={{ textDecoration: 'none', color: 'inherit' }}
                        >
                          <span>{a.question}</span>
                          <span style={{ color: 'var(--text-muted)' }}>→</span>
                        </a>
                      ))}
                    </div>
                  ) : (
                    <p style={{ fontSize: '0.8rem', color: 'var(--text-muted)' }}>No study history yet.</p>
                  )}
                </div>
              )}
            </div>
          </div>
          )}
          
          {/* Center Column: Bible Text Reader */}
          <div className={`${styles.textPanel} glass-card`} ref={readerScrollRef}>
            {loadingChapter ? (
              <div className={styles.loadingWrapper}>
                <div className="skeleton" style={{ height: '30px', width: '200px', marginBottom: '20px' }} />
                {Array.from({ length: 15 }).map((_, i) => (
                  <div key={i} className="skeleton" style={{ height: '20px', width: '100%', marginBottom: '12px' }} />
                ))}
              </div>
            ) : chapterError ? (
              <div className={styles.errorBox}>
                <p>⚠️ {chapterError}</p>
                <button onClick={() => window.location.reload()} className={styles.retryBtn}>Retry</button>
              </div>
            ) : (
              <div className={styles.versesList}>
                <div className={styles.headerAudioControls}>
                  <h1 className={`${styles.chapterHeader} text-serif`}>
                    {selectedBook} {selectedChapter}
                  </h1>
                  <div style={{ display: 'flex', alignItems: 'center', gap: '8px', flexWrap: 'wrap' }}>
                    <button
                      onClick={() => setIsStudyGuideOpen(true)}
                      className={styles.audioBtn}
                      title="Print or export chapter study worksheet"
                    >
                      <Printer size={13} style={{ marginRight: '4px', verticalAlign: 'middle' }} /> Study Sheet
                    </button>
                    <button
                      onClick={handleExportObsidian}
                      disabled={exportingObsidian}
                      className={styles.audioBtn}
                      title="Export knowledge vault and notes to Obsidian (.zip)"
                    >
                      <Download size={13} style={{ marginRight: '4px', verticalAlign: 'middle' }} /> {exportingObsidian ? 'Exporting…' : 'Obsidian'}
                    </button>
                    <button
                      onClick={handlePlayChapterAudio}
                      className={`${styles.audioBtn} ${isSpeaking ? styles.audioBtnActive : ''}`}
                      title="Listen to full chapter using Text-to-Speech"
                    >
                      {isSpeaking ? '⏹ Stop Audio' : '🔊 Listen Chapter'}
                    </button>
                  </div>
                </div>
                <div className={styles.versesWrapper}>
                  {parallelMode && (
                    <div className={styles.parallelHeaderRow}>
                      <div className={styles.parallelHeader}>{selectedTranslation.toUpperCase()}</div>
                      <div className={styles.parallelHeader}>{translationB.toUpperCase()}</div>
                    </div>
                  )}
                  {verses.map((v) => {
                    const vKey = `${selectedBook}:${selectedChapter}:${v.verse}`;
                    const hlColor = highlights[vKey] || highlights[`${selectedBook}-${selectedChapter}-${v.verse}`];
                    const hlClass = hlColor === 'yellow' ? styles.highlightYellow :
                                    hlColor === 'green'  ? styles.highlightGreen :
                                    hlColor === 'blue'   ? styles.highlightBlue :
                                    hlColor === 'red'    ? styles.highlightRed : '';
                    const isSelected = selectedVerse?.verse === v.verse;
                    const isCurrentlySpeaking = speakingVerse === v.verse;
                    const vB = parallelMode ? versesB.find((x) => x.verse === v.verse) : null;
                    return (
                      <div
                        key={v.verse}
                        id={`verse-${v.verse}`}
                        className={`${styles.verseRow} ${isSelected ? styles.activeVerseRow : ''} ${hlClass} ${parallelMode ? styles.parallelVerseRow : ''}`}
                        onClick={() => {
                          setSelectedVerse(v);
                        }}
                      >
                        <span className={styles.verseNumber}>
                          {isCurrentlySpeaking ? '🔊' : v.verse}
                        </span>
                        {parallelMode ? (
                          <div className={styles.parallelColumns}>
                            <div className={`${styles.verseText} text-serif`}>
                              {renderInteractiveVerseText(v)}
                            </div>
                            <div className={`${styles.verseText} text-serif`}>
                              {vB ? renderInteractiveVerseText(vB) : <span className={styles.missingVerse}>—</span>}
                            </div>
                          </div>
                        ) : (
                          <p className={`${styles.verseText} text-serif`}>
                            {renderInteractiveVerseText(v)}
                          </p>
                        )}
                        
                        {/* Hover Quick Actions */}
                        <div className={styles.rowActions}>
                          <div className={styles.colorPicker} onClick={(e) => e.stopPropagation()}>
                            <span
                              className={`${styles.colorDot} ${styles.colorDotYellow}`}
                              title="Highlight Yellow"
                              onClick={() => handleSetHighlight(vKey, 'yellow')}
                            />
                            <span
                              className={`${styles.colorDot} ${styles.colorDotGreen}`}
                              title="Highlight Green"
                              onClick={() => handleSetHighlight(vKey, 'green')}
                            />
                            <span
                              className={`${styles.colorDot} ${styles.colorDotBlue}`}
                              title="Highlight Blue"
                              onClick={() => handleSetHighlight(vKey, 'blue')}
                            />
                            <span
                              className={`${styles.colorDot} ${styles.colorDotRed}`}
                              title="Highlight Red"
                              onClick={() => handleSetHighlight(vKey, 'red')}
                            />
                            {hlColor && (
                              <span
                                className={`${styles.colorDot} ${styles.colorDotClear}`}
                                title="Clear Highlight"
                                onClick={() => handleSetHighlight(vKey, null)}
                              />
                            )}
                          </div>
                          <button
                            title="Listen to verse audio"
                            onClick={(e) => {
                              e.stopPropagation();
                              handlePlaySingleVerseAudio(v);
                            }}
                            className={styles.actionBtn}
                          >
                            <Volume2 size={13} style={{ marginRight: '4px', verticalAlign: 'middle' }} />
                            Listen
                          </button>
                          <button
                            title="Perform AI Study on this verse"
                            onClick={(e) => {
                              e.stopPropagation();
                              setSelectedVerse(v);
                              openStudyPanel('study', e.currentTarget);
                            }}
                            className={styles.actionBtn}
                          >
                            <Sparkles size={13} style={{ marginRight: '4px', verticalAlign: 'middle' }} />
                            Study
                          </button>
                          <button
                            title="Compare translations side-by-side"
                            onClick={(e) => {
                              e.stopPropagation();
                              setSelectedVerse(v);
                              openStudyPanel('compare', e.currentTarget);
                            }}
                            className={styles.actionBtn}
                          >
                            <Scale size={13} style={{ marginRight: '4px', verticalAlign: 'middle' }} />
                            Compare
                          </button>
                          <button
                            title="Copy verse reference"
                            onClick={(e) => {
                              e.stopPropagation();
                              handleCopyVerse(v);
                            }}
                            className={styles.actionBtn}
                          >
                            <Copy size={13} style={{ marginRight: '4px', verticalAlign: 'middle' }} />
                            Copy
                          </button>
                        </div>
                      </div>
                    );
                  })}
                </div>
              </div>
            )}
          </div>

          {/* Right Column: AI Study & Tools Panel */}
          {showRightStudy && (
          <div id="bibledesk-study-panel" className={`${styles.studyPanel} glass-card`} role="region" aria-label="Study Tools">
            <div className={styles.mobileSheetHeader}>
              <span className={styles.mobileSheetHandle} aria-hidden="true" />
              <span className={styles.mobileSheetTitle}>Study Tools</span>
              <button
                ref={studyCloseBtnRef}
                type="button"
                className={styles.mobileSheetCloseBtn}
                onClick={() => closeStudyPanel(true)}
                aria-label="Close Study Sheet"
              >
                Close
              </button>
            </div>
            <div className={styles.toolboxWrapper}>
              <div className={styles.studyToolbar}>
                <div
                  className={styles.tabsHeader}
                  role="tablist"
                  aria-label="Study tools"
                  onKeyDown={navigateStudyTabs}
                >
                  {STUDY_TABS.map(([id, label]) => (
                    <button
                      key={id}
                      id={`study-tab-${id}`}
                      ref={activeTab === id ? activeStudyTabRef : undefined}
                      type="button"
                      role="tab"
                      aria-selected={activeTab === id}
                      aria-controls="study-tabpanel"
                      tabIndex={activeTab === id ? 0 : -1}
                      className={`${styles.tabLink} ${activeTab === id ? styles.activeTabLink : ''}`}
                      onClick={() => setActiveTab(id)}
                    >
                      {label}
                    </button>
                  ))}
                </div>
                <div className={styles.studyActions}>
                  <button
                    className={`${styles.panelCloseBtn} ${isStudyExpanded ? styles.panelToggleBtnActive : ''}`}
                    onClick={() => setIsStudyExpanded(!isStudyExpanded)}
                    title={isStudyExpanded ? "Standard Width" : "Expand Study Panel Width"}
                    aria-label="Expand Study Width"
                    aria-pressed={isStudyExpanded}
                  >
                    <Columns2 size={13} />
                  </button>
                  <button
                    className={styles.panelCloseBtn}
                    onClick={() => closeStudyPanel(true)}
                    title="Collapse Study Panel"
                    aria-label="Collapse Study Panel"
                  >
                    <PanelRightClose size={13} />
                  </button>
                </div>
              </div>

              <div
                id="study-tabpanel"
                role="tabpanel"
                aria-labelledby={`study-tab-${activeTab}`}
                tabIndex={0}
                className={styles.tabContent}
              >
                
                {/* TAB 0: Concordance Keyword / Strongs Search (Always Active) */}
                {activeTab === 'search' && (
                  <div id="search-tab" className={styles.tabPanel}>
                    <div className={styles.searchContainer}>
                      <form onSubmit={handleSearchSubmit} className={styles.searchForm}>
                        <input
                          type="text"
                          value={searchQuery}
                          onChange={(e) => setSearchQuery(e.target.value)}
                          placeholder="Search word, phrase, or Strong's tag (e.g. grace, G2889)..."
                          className={styles.searchInput}
                        />
                        <button type="submit" disabled={searching} className={styles.searchBtn}>
                          {searching ? '...' : 'Search'}
                        </button>
                      </form>

                      {searchError && <p className={styles.searchError}>⚠️ {searchError}</p>}

                      {searching ? (
                        <div className={styles.tabLoading}>
                          <span className={styles.pulseGlow} />
                          <p>Searching the scriptures…</p>
                        </div>
                      ) : searchResults.length > 0 ? (
                        <div className={styles.searchResultsList}>
                          <p className={styles.searchCount}>Found {searchTotal} occurrences (showing top {searchResults.length}):</p>
                          {searchResults.map((res, i) => (
                            <div
                              key={i}
                              className={styles.searchCard}
                              onClick={() => handleNavigateFromSearch(res)}
                              title={`Jump to ${res.reference} in the reader`}
                            >
                              <span className={styles.searchRef}><BookOpen size={13} style={{ marginRight: '4px', verticalAlign: 'middle' }} />{res.reference}</span>
                              <p className={`${styles.searchText} text-serif`}>&quot;{res.text}&quot;</p>
                            </div>
                          ))}
                        </div>
                      ) : (
                        <p className={styles.searchHint}>
                          Type a keyword (e.g. &quot;covenant&quot;, &quot;repent&quot;) or a Strong&apos;s concordance tag (e.g. &quot;G746&quot;, &quot;H430&quot;) to run a full-text search.
                        </p>
                      )}
                    </div>
                  </div>
                )}

                {/* Other study tabs require a selected verse */}
                {activeTab !== 'search' && activeTab !== 'research' && activeTab !== 'connected' && !selectedVerse && (
                  <div className={styles.noSelection}>
                    <BookOpen size={24} style={{ color: 'var(--gold-400)', marginBottom: '8px' }} />
                    <p>Select a verse in the reader to view original language study, comparisons, cross-references, and write notes.</p>
                  </div>
                )}

                {/* Research Assistant without verse selection */}
                {activeTab === 'research' && !selectedVerse && (
                  <div id="research-tab" className={styles.tabPanel}>
                    <ResearchAssistant
                      initialVerseRef={`${selectedBook} ${selectedChapter}`}
                      onSaveToNotes={(finding) => {
                        const newContent = notes ? `${notes}\n\n${finding.summary}` : finding.summary;
                        handleSaveNote(newContent);
                        setActiveTab('notes');
                        showToast('Saved research findings to notes!');
                      }}
                    />
                  </div>
                )}

                {activeTab !== 'search' && selectedVerse && (
                  <>
                    {/* Selected Verse Info Bar */}
                    <div className={styles.verseInfoBanner}>
                      <strong>Study Target:</strong> {selectedVerse.book_name || selectedBook} {selectedVerse.chapter || selectedChapter}:{selectedVerse.verse}
                    </div>

                    {/* TAB: Research Assistant (targeted verse) */}
                    {activeTab === 'research' && (
                      <div id="research-tab" className={styles.tabPanel}>
                        <ResearchAssistant
                          initialVerseRef={`${selectedVerse.book_name || selectedBook} ${selectedVerse.chapter || selectedChapter}:${selectedVerse.verse}`}
                          onSaveToNotes={(finding) => {
                            const newContent = notes ? `${notes}\n\n${finding.summary}` : finding.summary;
                            handleSaveNote(newContent);
                            setActiveTab('notes');
                            showToast('Saved research findings to notes!');
                          }}
                        />
                      </div>
                    )}

                    {/* TAB 1: AI Study */}
                    {activeTab === 'study' && (
                    <div id="study-tab" className={styles.tabPanel}>
                      {loadingStudy ? (
                        <div className={styles.tabLoading}>
                          <span className={styles.pulseGlow} />
                          <p>AI analyzing scripture & context…</p>
                        </div>
                      ) : studyError ? (
                        <div className={styles.errorBox}>
                          <p>⚠️ {studyError}</p>
                          <button
                            onClick={() => {
                              const v = selectedVerse;
                              setSelectedVerse(null);
                              setTimeout(() => setSelectedVerse(v), 50);
                            }}
                            className={styles.retryBtn}
                          >
                            Retry Study Analysis
                          </button>
                        </div>
                      ) : studyAnswer ? (
                        <div>
                          <div style={{ display: 'flex', alignItems: 'center', gap: '0.5rem', marginBottom: '0.6rem' }}>
                            <ProvenanceBadge variant="ai" />
                            <span style={{ fontSize: '0.75rem', color: 'var(--text-muted)' }}>
                              AI-generated study guide — verify against Scripture.
                            </span>
                          </div>
                          <DimensionPanel answer={studyAnswer} shareSlug={studyShareSlug ?? undefined} />
                        </div>
                      ) : (
                        <p className={styles.emptyState}>No study guide generated for this verse yet. Select a verse in the reader to explore 5-dimension insights.</p>
                      )}
                    </div>
                  )}

                  {/* TAB 2: Compare translations */}
                  {activeTab === 'compare' && (
                    <div id="compare-tab" className={styles.tabPanel}>
                      {loadingCompare ? (
                        <div className={styles.tabLoading}>
                          <span className={styles.pulseGlow} />
                          <p>Fetching translation comparisons…</p>
                        </div>
                      ) : (
                        <div className={styles.comparisonList}>
                          {comparedVerses.map((cv, i) => (
                            <div key={i} className={styles.comparisonItem}>
                              <span className={styles.compareTranslationName}>{cv.translation}</span>
                              <p className={`${styles.compareText} text-serif`}>{cv.text}</p>
                            </div>
                          ))}
                        </div>
                      )}
                    </div>
                  )}

                  {/* TAB 3: Cross-References */}
                  {activeTab === 'references' && (
                    <div id="references-tab" className={styles.tabPanel}>
                      {/* B03: real Treasury of Scripture Knowledge cross-references
                          from the local lexicon route. */}
                      <div style={{ display: 'flex', alignItems: 'center', gap: '0.5rem', marginBottom: '0.6rem' }}>
                        <ProvenanceBadge variant="dictionary" />
                        <span style={{ fontSize: '0.75rem', color: 'var(--text-muted)' }}>
                          Treasury of Scripture Knowledge
                        </span>
                      </div>
                      {loadingRefs ? (
                        <div className={styles.tabLoading}>
                          <span className={styles.pulseGlow} />
                          <p>Loading cross-references…</p>
                        </div>
                      ) : refsError ? (
                        <div className={styles.errorBox}>
                          <p>⚠️ {refsError}</p>
                          <button
                            onClick={() => {
                              const v = selectedVerse;
                              setSelectedVerse(null);
                              setTimeout(() => setSelectedVerse(v), 50);
                            }}
                            className={styles.retryBtn}
                          >
                            Retry Cross-References
                          </button>
                        </div>
                      ) : crossRefs.length > 0 ? (
                        <div style={{ display: 'flex', flexDirection: 'column', gap: '0.4rem' }}>
                          {crossRefs.map((r, i) => (
                            <div
                              key={i}
                              className={styles.searchCard}
                              onClick={() => handleJumpToReference(r.reference)}
                              title={`Jump to ${r.reference} in the reader`}
                            >
                              <span className={styles.searchRef}><BookOpen size={13} style={{ marginRight: '4px', verticalAlign: 'middle' }} />{r.reference}</span>
                              {r.text && <p className={`${styles.searchText} text-serif`}>&quot;{r.text}&quot;</p>}
                            </div>
                          ))}
                        </div>
                      ) : (
                        <p className={styles.emptyState}>No cross-references found for this verse in the Treasury of Scripture Knowledge.</p>
                      )}
                    </div>
                  )}

                  {/* TAB 4: Notes */}
                  {activeTab === 'notes' && (
                    <div id="notes-tab" className={styles.tabPanel}>
                      <div className={styles.notesContainer}>
                        <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', marginBottom: '6px' }}>
                          <label htmlFor="notes-textarea" className={styles.notesLabel} style={{ margin: 0 }}>
                            Personal Study Notes
                          </label>
                          <span style={{ fontSize: '0.72rem', color: hasCloudSync && currentUser ? 'var(--dim-theological)' : 'var(--text-muted)' }}>
                            {hasCloudSync && currentUser ? '☁️ Cloud Synced' : '💾 Local Storage'}
                          </span>
                        </div>
                        <textarea
                          id="notes-textarea"
                          value={notes}
                          onChange={(e) => handleSaveNote(e.target.value)}
                          placeholder={`Write study notes, thoughts, or sermon outlines for ${selectedVerse.book_name || selectedBook} ${selectedVerse.chapter || selectedChapter}:${selectedVerse.verse} here...`}
                          className={styles.notesTextarea}
                        />
                        <div className={styles.notesFooter}>
                          {currentUser ? (
                            <span style={{ color: 'var(--dim-theological)' }}>☁️ Synced to cloud</span>
                          ) : (
                            <span>💾 Saved locally · <a href="/login" style={{ color: 'var(--sage)', textDecoration: 'underline' }}>Sign in to sync across devices</a></span>
                          )}
                          <button
                            type="button"
                            onClick={handleExportObsidian}
                            disabled={exportingObsidian}
                            style={{ marginLeft: 'auto', background: 'none', border: 'none', color: 'var(--sage)', cursor: 'pointer', fontSize: '0.75rem', textDecoration: 'underline' }}
                          >
                            {exportingObsidian ? 'Exporting…' : 'Export Obsidian (.zip)'}
                          </button>
                        </div>
                      </div>
                    </div>
                  )}
                  </>
                )}

                {/* TAB 5: Connected Knowledge */}
                {activeTab === 'connected' && (() => {
                  const currentRef = `${selectedBook} ${selectedChapter}${selectedVerse ? `:${selectedVerse.verse}` : ''}`;
                  const conn = resolveConnectionsForVerse(currentRef);
                  return (
                    <div id="connected-tab" className={styles.tabPanel}>
                      <div style={{ display: 'flex', flexDirection: 'column', gap: '0.85rem' }}>
                        <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', padding: '0.5rem 0', borderBottom: '1px solid rgba(181, 132, 20, 0.2)' }}>
                          <span style={{ fontSize: '0.85rem', fontWeight: 600 }}>Linked to {currentRef}</span>
                          <button
                            onClick={() => setIsKnowledgeDrawerOpen(true)}
                            style={{ background: 'none', border: '1px solid var(--gold-600)', color: 'var(--gold-600)', borderRadius: '4px', fontSize: '0.74rem', padding: '2px 8px', cursor: 'pointer', display: 'inline-flex', alignItems: 'center', gap: '4px' }}
                          >
                            <ExternalLink size={11} /> Open Drawer
                          </button>
                        </div>

                        {/* Strong's */}
                        <div>
                          <span style={{ fontSize: '0.75rem', textTransform: 'uppercase', letterSpacing: '0.05em', fontWeight: 700, color: 'var(--text-muted)' }}>
                            Original Languages (Strong&apos;s)
                          </span>{' '}
                          <ProvenanceBadge variant="curated" />
                          <div style={{ display: 'flex', flexWrap: 'wrap', gap: '0.35rem', marginTop: '0.3rem' }}>
                            {conn.strongs.map((s) => (
                              <a
                                key={s.code}
                                href={`/bible?strongs=${encodeURIComponent(s.code)}`}
                                onClick={(e) => {
                                  e.preventDefault();
                                  openStrongsDefinition(s.code);
                                }}
                                style={{ background: 'rgba(181, 132, 20, 0.1)', border: '1px solid rgba(181, 132, 20, 0.25)', borderRadius: '4px', padding: '3px 8px', fontSize: '0.78rem', cursor: 'pointer', textDecoration: 'none', color: 'inherit' }}
                                title={s.definition}
                              >
                                <strong>{s.code}</strong> {s.lemma} ({s.transliteration})
                              </a>
                            ))}
                            {conn.strongs.length === 0 && !strongsCode && (
                              <span className={styles.searchHint}>
                                No verse-level Strong&apos;s tags are available for this passage yet. Look up a known G/H number directly; BibleDesk will not guess the underlying word.
                              </span>
                            )}
                          </div>
                          {/* B03: real dictionary definition for the clicked chip */}
                          {strongsCode && (
                            <div className={styles.searchCard} style={{ cursor: 'default', marginTop: '0.5rem' }}>
                              <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: '0.5rem' }}>
                                <span className={styles.searchRef}>
                                  <BookOpen size={13} style={{ marginRight: '4px', verticalAlign: 'middle' }} />
                                  {strongsCode}{strongsDef ? ` — ${strongsDef.lemma}` : ''}
                                </span>
                                <ProvenanceBadge variant="dictionary" />
                              </div>
                              {loadingStrongs ? (
                                <p className={styles.searchHint}>Loading definition…</p>
                              ) : strongsError ? (
                                <p className={styles.searchError}>⚠️ {strongsError}</p>
                              ) : strongsDef ? (
                                <>
                                  <p style={{ fontSize: '0.8rem', color: 'var(--text-secondary)', margin: '0.35rem 0 0' }}>
                                    {strongsDef.translit}
                                    {strongsDef.pronunciation && ` · ${strongsDef.pronunciation}`}
                                  </p>
                                  <p className={`${styles.searchText} text-serif`} style={{ marginTop: '0.35rem' }}>
                                    {strongsDef.strongs_def}
                                  </p>
                                  <p style={{ fontSize: '0.78rem', color: 'var(--text-muted)', margin: '0.35rem 0 0' }}>
                                    KJV gloss: {strongsDef.kjv_def}
                                  </p>
                                  {strongsDef.derivation && (
                                    <p style={{ fontSize: '0.75rem', color: 'var(--text-muted)', margin: '0.25rem 0 0' }}>
                                      {strongsDef.derivation}
                                    </p>
                                  )}
                                </>
                              ) : null}
                              <button
                                onClick={() => { setStrongsCode(null); setStrongsDef(null); setStrongsError(null); }}
                                className={styles.retryBtn}
                                style={{ marginTop: '0.5rem' }}
                              >
                                Close
                              </button>
                            </div>
                          )}
                        </div>

                        {/* Sermons */}
                        <div>
                          <span style={{ fontSize: '0.75rem', textTransform: 'uppercase', letterSpacing: '0.05em', fontWeight: 700, color: 'var(--text-muted)' }}>
                            Linked Sermons ({conn.sermons.length})
                          </span>
                          {conn.sermons.length > 0 ? (
                            <div style={{ display: 'flex', flexDirection: 'column', gap: '0.4rem', marginTop: '0.3rem' }}>
                              {conn.sermons.map((s) => (
                                <div
                                  key={s.id}
                                  style={{ padding: '6px 10px', background: '#ffffff', border: '1px solid rgba(181, 132, 20, 0.2)', borderRadius: '4px', color: 'var(--text-primary)', fontSize: '0.82rem' }}
                                >
                                  <strong>{s.title}</strong>
                                  {s.excerpt && <p style={{ margin: '2px 0 0', fontSize: '0.75rem', color: 'var(--text-secondary)' }}>{s.excerpt}</p>}
                                </div>
                              ))}
                            </div>
                          ) : (
                            <p style={{ fontSize: '0.78rem', color: 'var(--text-muted)', margin: '0.3rem 0 0' }}>No local sermon outlines reference this chapter yet.</p>
                          )}
                        </div>

                        {/* Prayers */}
                        <div>
                          <span style={{ fontSize: '0.75rem', textTransform: 'uppercase', letterSpacing: '0.05em', fontWeight: 700, color: 'var(--text-muted)' }}>
                            Linked Prayers ({conn.prayers.length})
                          </span>
                          {conn.prayers.length > 0 ? (
                            <div style={{ display: 'flex', flexDirection: 'column', gap: '0.4rem', marginTop: '0.3rem' }}>
                              {conn.prayers.map((p) => (
                                <a
                                  key={p.id}
                                  href="/prayer"
                                  style={{ padding: '6px 10px', background: '#ffffff', border: '1px solid rgba(181, 132, 20, 0.2)', borderRadius: '4px', textDecoration: 'none', color: 'var(--text-primary)', fontSize: '0.82rem' }}
                                >
                                  <strong>{p.title}</strong>
                                  {p.text && <p style={{ margin: '2px 0 0', fontSize: '0.75rem', color: 'var(--text-secondary)' }}>{p.text}</p>}
                                </a>
                              ))}
                            </div>
                          ) : (
                            <p style={{ fontSize: '0.78rem', color: 'var(--text-muted)', margin: '0.3rem 0 0' }}>No prayers tagged with this passage.</p>
                          )}
                        </div>

                        {/* Catechisms */}
                        {conn.catechisms.length > 0 && (
                          <div>
                            <span style={{ fontSize: '0.75rem', textTransform: 'uppercase', letterSpacing: '0.05em', fontWeight: 700, color: 'var(--text-muted)' }}>
                              Catechisms & Creeds
                            </span>
                            <div style={{ display: 'flex', flexDirection: 'column', gap: '0.4rem', marginTop: '0.3rem' }}>
                              {conn.catechisms.map((c, i) => (
                                <a
                                  key={i}
                                  href="/study-resources?tab=catechism"
                                  style={{ padding: '6px 10px', background: '#ffffff', border: '1px solid rgba(181, 132, 20, 0.2)', borderRadius: '4px', textDecoration: 'none', color: 'var(--text-primary)', fontSize: '0.8rem' }}
                                >
                                  <div style={{ fontWeight: 600, color: 'var(--gold-600)' }}>{c.catechism} Q{c.qNum}</div>
                                  <div style={{ fontSize: '0.76rem', color: 'var(--text-secondary)', marginTop: '2px' }}>{c.question}</div>
                                </a>
                              ))}
                            </div>
                          </div>
                        )}
                      </div>
                    </div>
                  );
                })()}
              </div>
            </div>
          </div>
          )}

        </div>
      </main>

      <ConnectedKnowledgeDrawer
        isOpen={isKnowledgeDrawerOpen}
        onClose={() => setIsKnowledgeDrawerOpen(false)}
        entityType="verse"
        entityId={`${selectedBook} ${selectedChapter}${selectedVerse ? `:${selectedVerse.verse}` : ''}`}
      />

      <QuickJumpModal
        isOpen={isQuickJumpOpen}
        onClose={() => setIsQuickJumpOpen(false)}
        onSelect={(book, chapter, verse) => {
          setSelectedBook(normalizeCanonicalBook(book) ?? book);
          setSelectedChapter(chapter);
          if (verse) {
            setVerseJump({ verse });
          }
        }}
      />

      <StudyGuideModal
        isOpen={isStudyGuideOpen}
        onClose={() => setIsStudyGuideOpen(false)}
        book={selectedBook}
        chapter={selectedChapter}
        translation={selectedTranslation}
        verses={verses}
        notes={notes}
        crossRefs={crossRefs.map(r => ({ to: r.reference }))}
        strongsData={
          strongsDef
            ? [{ code: strongsDef.number, lemma: strongsDef.lemma, definition: strongsDef.strongs_def }]
            : []
        }
      />

      <OnboardingModal
        forceOpen={isOnboardingOpen}
        onClose={() => setIsOnboardingOpen(false)}
        onComplete={(prefs) => {
          setIsOnboardingOpen(false);
          if (prefs.translation) {
            setSelectedTranslation(prefs.translation);
          }
        }}
      />
    </>
  );
}

export default function BibleReaderPage() {
  return (
    <Suspense fallback={<div className="container" style={{ padding: '2rem', textAlign: 'center' }}>Loading reader…</div>}>
      <BibleReaderContent />
    </Suspense>
  );
}
