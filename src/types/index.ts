// BibleDesk — Shared TypeScript Types
// All types used across the app are defined here.

export type TranslationId = 'web' | 'kjv' | 'asv' | 'darby' | 'bbe' | 'ylt';

export interface Translation {
  id: TranslationId;
  name: string;
  description: string;
}

// Public reader and API choices. KJV stays readable as a historical ID pending rights review.
export const TRANSLATIONS: Translation[] = [
  { id: 'web', name: 'World English Bible', description: 'Modern English' },
  { id: 'asv', name: 'American Standard Version', description: 'Literal translation, 1901' },
  { id: 'darby', name: 'Darby Bible', description: '19th-century translation by J. N. Darby' },
  { id: 'bbe', name: 'Bible in Basic English', description: 'Simple English vocabulary' },
  { id: 'ylt', name: 'Young\'s Literal Translation', description: 'Word-for-word translation' },
];

export function isPublicTranslation(value: unknown): value is TranslationId {
  return TRANSLATIONS.some(t => t.id === value);
}

export function isStoredTranslation(value: unknown): value is TranslationId {
  return value === 'kjv' || isPublicTranslation(value);
}

// ── Bible API ────────────────────────────────────────────────────────────────

export interface BibleVerse {
  book_id: string;
  book_name: string;
  chapter: number;
  verse: number;
  text: string;
}

export interface BiblePassage {
  reference: string;
  verses: BibleVerse[];
  text: string;
  translation_id: string;
  translation_name: string;
  translation_note: string;
}

// ── AI Answer ────────────────────────────────────────────────────────────────

export interface Dimension {
  title: string;
  content: string;
  citations: string[];       // e.g. ["John 3:16", "Romans 8:28"]
  key_points: string[];      // 2–4 bullet highlights
}

export interface BibleAnswer {
  id: string;                // UUID stored in Railway PostgreSQL
  question: string;
  summary: string;           // 1–2 sentence overview shown above tabs
  dimensions: {
    scripture: Dimension;         // 📖 What the text says
    historical: Dimension;        // 🏗️ Cultural/historical context
    original_language: Dimension; // 🔤 Hebrew/Greek word meanings
    theological: Dimension;       // ✝️ Church teaching & interpretation
    practical: Dimension;         // 🌱 Application to life today
  };
  translation_used: TranslationId;
  confidence: 'high' | 'medium' | 'low';
  disclaimer?: string;
  /**
   * Moderation status set by the pipeline.
   * - 'approved'      — ready to display
   * - 'under_review'  — auto-flagged by Stage 1 (sensitivity_level high or auto_flag true)
   * - 'rejected'      — manually rejected by a moderator
   */
  status: 'approved' | 'under_review' | 'rejected';
  created_at: string;
}

export type DimensionKey = keyof BibleAnswer['dimensions'];

export interface DimensionMeta {
  key: DimensionKey;
  emoji: string;
  label: string;
  shortLabel: string;
  description: string;
  color: string;             // CSS custom property name
}

export const DIMENSION_META: DimensionMeta[] = [
  { 
    key: 'scripture',         
    emoji: '📖', 
    label: 'Biblical Foundation', 
    shortLabel: 'Scripture', 
    description: 'Direct scriptural evidence, primary text, and literary context.',
    color: '--dim-scripture' 
  },
  { 
    key: 'historical',        
    emoji: '🏛️', 
    label: 'Historical Setting', 
    shortLabel: 'History', 
    description: 'Ancient Near East / Greco-Roman era, cultural customs, authorship, and audience.',
    color: '--dim-historical' 
  },
  { 
    key: 'original_language', 
    emoji: '📜', 
    label: 'Original Languages', 
    shortLabel: 'Lexicon', 
    description: "Strong's Greek & Hebrew lemmas, root definitions, and transliterations.",
    color: '--dim-language' 
  },
  { 
    key: 'theological',       
    emoji: '⚖️', 
    label: 'Systematic Theology', 
    shortLabel: 'Theology', 
    description: 'Doctrinal coherence, biblical covenants, and historic church consensus.',
    color: '--dim-theological' 
  },
  { 
    key: 'practical',         
    emoji: '💡', 
    label: 'Life Application', 
    shortLabel: 'Application', 
    description: 'Practical discipleship, spiritual formation, and actionable modern guidance.',
    color: '--dim-practical' 
  },
];

// ── API Request/Response ─────────────────────────────────────────────────────

export interface AskRequest {
  question: string;
  translation?: TranslationId;
}

export interface AskResponse {
  success: true;
  answer: BibleAnswer;
  /** Short 8-char slug for /share/[slug] — only present on new pipeline answers */
  shareSlug?: string;
}

export interface ErrorResponse {
  success: false;
  error: string;
  code: 'RATE_LIMITED' | 'INVALID_INPUT' | 'AI_ERROR' | 'BIBLE_API_ERROR' | 'AUTH_REQUIRED' | 'INVALID_API_KEY' | 'UNKNOWN';
}

export type ApiResponse = AskResponse | ErrorResponse;

// ── Universal Connected Knowledge ──────────────────────────────────────────

export interface ConnectedVerse {
  ref: string;
  book: string;
  chapter: number;
  verse?: number;
  text?: string;
}

export interface ConnectedStrongs {
  code: string;
  lemma: string;
  transliteration?: string;
  definition: string;
  partOfSpeech?: string;
}

export interface ConnectedPrayer {
  id: string;
  title: string;
  text?: string;
  category?: string;
  urgency?: string;
  isPrivate?: boolean;
  contactName?: string;
  createdAt?: string;
}

export interface ConnectedSermon {
  id: string;
  title: string;
  excerpt?: string;
  updated_at?: string;
}

export interface ConnectedCatechism {
  catechism: string;
  qNum: number;
  question: string;
  answer: string;
  tradition?: string;
}

export interface ConnectedKnowledge {
  queryEntity: {
    type: 'verse' | 'strongs' | 'sermon' | 'prayer' | 'doctrine' | 'keyword';
    identifier: string;
    label: string;
  };
  verses: ConnectedVerse[];
  strongs: ConnectedStrongs[];
  prayers: ConnectedPrayer[];
  sermons: ConnectedSermon[];
  catechisms: ConnectedCatechism[];
}
