'use client';

import { useState, useRef, useEffect, FormEvent } from 'react';
import { Sparkles, BookOpen, Search, Key, Clock } from 'lucide-react';
import { TRANSLATIONS, type TranslationId } from '@/types';
import styles from './SearchBar.module.css';

const EXAMPLE_QUESTIONS = [
  "What does the Bible say about forgiveness?",
  "Who was King David and why is he important?",
  "What is the meaning of John 3:16?",
  "How should Christians handle anxiety and worry?",
  "What does Proverbs say about wisdom?",
  "What happened at Pentecost?",
];

interface SearchBarProps {
  onSubmit: (question: string, translation: TranslationId, isNonAI?: boolean) => void;
  isLoading: boolean;
  placeholder?: string;
  rateLimit?: {
    remaining: number;
    limit: number;
    resetAt?: string;
  } | null;
  onOpenApiKeyModal?: () => void;
}

export default function SearchBar({
  onSubmit,
  isLoading,
  placeholder,
  rateLimit,
  onOpenApiKeyModal,
}: SearchBarProps) {
  const [question, setQuestion] = useState('');
  const [translation, setTranslation] = useState<TranslationId>('web');
  const [isNonAI, setIsNonAI] = useState(false);
  const [countdown, setCountdown] = useState<string>('');
  const textareaRef = useRef<HTMLTextAreaElement>(null);
  const MAX = 500;

  const isRateLimited = Boolean(
    rateLimit && rateLimit.remaining === 0 && !isNonAI
  );

  useEffect(() => {
    if (!isRateLimited) {
      setCountdown('');
      return;
    }

    function updateTimer() {
      const target = rateLimit?.resetAt
        ? new Date(rateLimit.resetAt).getTime()
        : Date.now() + 3600 * 1000;
      const diff = Math.max(0, target - Date.now());
      if (diff <= 0) {
        setCountdown('Ready');
        return;
      }
      const h = Math.floor(diff / (1000 * 60 * 60));
      const m = Math.floor((diff % (1000 * 60 * 60)) / (1000 * 60));
      const s = Math.floor((diff % (1000 * 60)) / 1000);
      setCountdown(
        `${h.toString().padStart(2, '0')}h ${m.toString().padStart(2, '0')}m ${s.toString().padStart(2, '0')}s`
      );
    }

    updateTimer();
    const interval = setInterval(updateTimer, 1000);
    return () => clearInterval(interval);
  }, [isRateLimited, rateLimit?.resetAt]);

  function handleSubmit(e: FormEvent) {
    e.preventDefault();
    const q = question.trim();
    if (!q || isLoading) return;
    onSubmit(q, translation, isNonAI);
  }

  function handleUseExample(q: string) {
    setQuestion(q);
    textareaRef.current?.focus();
  }

  const remaining = MAX - question.length;
  const isWarn    = remaining < 80;

  return (
    <div className={styles.wrapper}>
      <form onSubmit={handleSubmit} className={styles.form} aria-label="Bible study question form">
        <div className={styles.inputRow}>
          <div className={styles.textareaWrapper}>
            <textarea
              ref={textareaRef}
              id="bible-question"
              className={`${styles.textarea} ${isRateLimited ? styles.textareaDisabled : ''}`}
              value={question}
              onChange={(e) => setQuestion(e.target.value.slice(0, MAX))}
              placeholder={
                isRateLimited
                  ? `Daily free AI limit reached (0/${rateLimit?.limit || 5}). Resets in ${countdown || 'calculating...'}`
                  : placeholder || "Ask anything about the Bible… What does God say about forgiveness? Who wrote the Psalms? What is the Great Commission?"
              }
              rows={3}
              maxLength={MAX}
              aria-label="Your Bible question"
              aria-describedby="question-hint"
              disabled={isLoading || isRateLimited}
              onKeyDown={(e) => {
                if (e.key === 'Enter' && (e.ctrlKey || e.metaKey)) handleSubmit(e as unknown as FormEvent);
              }}
            />
            {isRateLimited && (
              <div className={styles.rateLimitOverlay}>
                <div className={styles.rateLimitBadge}>
                  <Clock size={15} className={styles.clockIcon} />
                  <span>Daily Free AI Limit Reached</span>
                  <span className={styles.timerBadge}>{countdown || '1h 00m 00s'}</span>
                </div>
                <div className={styles.rateLimitActions}>
                  {onOpenApiKeyModal && (
                    <button
                      type="button"
                      className={styles.unlockBtn}
                      onClick={onOpenApiKeyModal}
                    >
                      <Key size={13} />
                      <span>Add Free Key for Unlimited Answers</span>
                    </button>
                  )}
                  <button
                    type="button"
                    className={styles.concordanceBtn}
                    onClick={() => setIsNonAI(true)}
                  >
                    <BookOpen size={13} />
                    <span>Concordance Search (Always Free)</span>
                  </button>
                </div>
              </div>
            )}
            <span className={`${styles.charCount} ${isWarn ? styles.warn : ''}`} aria-live="polite">
              {remaining}
            </span>

            {/* Inline Slash Command Suggestions */}
            {question.startsWith('/') && !question.includes('\n') && (
              <div className={styles.slashPopover} role="listbox" aria-label="Slash commands">
                {[
                  { cmd: '/verse', desc: 'Jump or search Scripture passage' },
                  { cmd: '/encourage', desc: 'Find topical promises & comfort' },
                  { cmd: '/pray', desc: 'Submit a prayer request' },
                  { cmd: '/strongs', desc: 'Lookup Strong’s Greek/Hebrew definition' },
                  { cmd: '/sdk', desc: 'Open Developer SDK & MCP docs' },
                ]
                  .filter(item => item.cmd.startsWith(question.split(' ')[0].toLowerCase()))
                  .map(item => (
                    <button
                      key={item.cmd}
                      type="button"
                      className={styles.slashItem}
                      onClick={() => {
                        setQuestion(`${item.cmd} `);
                        textareaRef.current?.focus();
                      }}
                    >
                      <span className={styles.slashName}>{item.cmd}</span>
                      <span className={styles.slashDesc}>{item.desc}</span>
                    </button>
                  ))}
              </div>
            )}
          </div>
        </div>

        <div className={styles.controls}>
          {/* Translation pill switcher */}
          <div className={styles.translationRow} role="group" aria-label="Bible translation">
            <span className={styles.translationLabel}>Translation</span>
            <div className={styles.translationPills}>
              {TRANSLATIONS.map((t) => (
                <button
                  key={t.id}
                  type="button"
                  className={`${styles.translationPill} ${translation === t.id ? styles.translationPillActive : ''}`}
                  onClick={() => setTranslation(t.id)}
                  disabled={isLoading}
                  aria-pressed={translation === t.id}
                  title={t.name}
                >
                  {t.id.toUpperCase()}
                </button>
              ))}
            </div>
            <span className={styles.translationName}>
              {TRANSLATIONS.find((t) => t.id === translation)?.name}
            </span>
          </div>

          {/* Mode switch: AI vs Direct Concordance */}
          <div className={styles.modeToggleRow}>
            <button
              type="button"
              className={`${styles.modeToggleBtn} ${!isNonAI ? styles.modeToggleActive : ''}`}
              onClick={() => setIsNonAI(false)}
              disabled={isLoading}
            >
              <Sparkles size={14} style={{ marginRight: '6px', verticalAlign: 'middle' }} />
              AI 5-Stage Study
            </button>
            <button
              type="button"
              className={`${styles.modeToggleBtn} ${isNonAI ? styles.modeToggleActive : ''}`}
              onClick={() => setIsNonAI(true)}
              disabled={isLoading}
              title="Direct Scripture & Concordance Search without AI calls"
            >
              <BookOpen size={14} style={{ marginRight: '6px', verticalAlign: 'middle' }} />
              Concordance Search
            </button>
          </div>

          <button
            type="submit"
            className={styles.submitBtn}
            disabled={isLoading || question.trim().length < 3}
            aria-label={isLoading ? 'Searching…' : 'Study this question'}
          >
            {isLoading ? (
              <>
                <span className={styles.spinner} aria-hidden="true" />
                Searching…
              </>
            ) : isNonAI ? (
              <>
                <Search size={15} style={{ marginRight: '6px', verticalAlign: 'middle' }} />
                Search Text
              </>
            ) : (
              <>
                <Sparkles size={15} style={{ marginRight: '6px', verticalAlign: 'middle' }} />
                Study This
              </>
            )}
          </button>
        </div>
      </form>

      <div className={styles.examples} aria-label="Example questions">
        <p className={styles.examplesLabel} id="question-hint">Try asking:</p>
        <div className={styles.exampleChips} role="list">
          {EXAMPLE_QUESTIONS.map((q) => (
            <button
              key={q}
              role="listitem"
              className={styles.chip}
              onClick={() => handleUseExample(q)}
              type="button"
              disabled={isLoading}
              aria-label={`Use example: ${q}`}
            >
              {q}
            </button>
          ))}
        </div>
      </div>
    </div>
  );
}
