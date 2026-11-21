'use client';

import { useState } from 'react';
import { Brain, Eye, EyeOff, Layers, Type, ChevronLeft, ChevronRight } from 'lucide-react';
import { MEMORY_VERSES, type MemoryVerse } from '@/lib/memoryData';
import styles from './memory.module.css';

export function MemoryPanel() {
  const [currentIndex, setCurrentIndex] = useState(0);
  const [practiceMode, setPracticeMode] = useState<'flashcard' | 'hide' | 'firstLetter'>('flashcard');
  const [revealed, setRevealed] = useState(false);
  const [hidePercent, setHidePercent] = useState<25 | 50 | 75 | 100>(50);

  const currentVerse: MemoryVerse = MEMORY_VERSES[currentIndex];

  function handleNext() {
    setCurrentIndex((i) => (i + 1) % MEMORY_VERSES.length);
    setRevealed(false);
  }

  function handlePrev() {
    setCurrentIndex((i) => (i - 1 + MEMORY_VERSES.length) % MEMORY_VERSES.length);
    setRevealed(false);
  }

  // Format text for Word Hide Mode
  function formatHideText(text: string) {
    const words = text.split(' ');
    return words
      .map((w, idx) => {
        const shouldHide =
          hidePercent === 100
            ? true
            : hidePercent === 75
            ? idx % 4 !== 3
            : hidePercent === 50
            ? idx % 2 === 0
            : idx % 4 === 0;
        return shouldHide ? '___' : w;
      })
      .join(' ');
  }

  // Format text for First Letter Mode
  function formatFirstLetterText(text: string) {
    const words = text.split(' ');
    return words
      .map((w) => {
        const clean = w.replace(/[^a-zA-Z]/g, '');
        const firstLetter = clean.charAt(0).toUpperCase();
        return firstLetter ? `${firstLetter}${w.slice(clean.length + 1)}` : w;
      })
      .join(' ');
  }

  return (
    <>
      <div>

          {/* Header */}
          <div className={styles.pageHeader}>
            <span className={styles.tag}><Brain size={13} style={{ marginRight: '5px', verticalAlign: 'middle' }} /> Scripture Memorization</span>
            <h1 className={`${styles.title} text-serif`}>Verse Memory &amp; Flashcards</h1>
            <p className={styles.subtitle}>
              Hide it in your heart. Practice top memory verses with interactive flashcards, word-hiding, and first-letter prompts.
            </p>
          </div>

          {/* Practice Mode Selector */}
          <div className={styles.modeRow}>
            <button
              className={`${styles.modeBtn} ${practiceMode === 'flashcard' ? styles.activeModeBtn : ''}`}
              onClick={() => { setPracticeMode('flashcard'); setRevealed(false); }}
            >
              <Layers size={14} style={{ marginRight: '6px', verticalAlign: 'middle' }} />
              Flashcards
            </button>
            <button
              className={`${styles.modeBtn} ${practiceMode === 'hide' ? styles.activeModeBtn : ''}`}
              onClick={() => { setPracticeMode('hide'); setRevealed(false); }}
            >
              <EyeOff size={14} style={{ marginRight: '6px', verticalAlign: 'middle' }} />
              Hide Words
            </button>
            <button
              className={`${styles.modeBtn} ${practiceMode === 'firstLetter' ? styles.activeModeBtn : ''}`}
              onClick={() => { setPracticeMode('firstLetter'); setRevealed(false); }}
            >
              <Type size={14} style={{ marginRight: '6px', verticalAlign: 'middle' }} />
              First Letter Prompt
            </button>
          </div>

          {/* Main Card */}
          <div className={styles.cardContainer}>
            <div className={`${styles.memoryCard} glass-card`}>
              <div className={styles.cardHeader}>
                <span className={styles.categoryBadge}>{currentVerse.category}</span>
                <span className={styles.verseCounter}>
                  Verse {currentIndex + 1} of {MEMORY_VERSES.length}
                </span>
              </div>

              <h2 className={`${styles.reference} text-serif`}>{currentVerse.reference}</h2>

              {/* Mode 1: Flashcard */}
              {practiceMode === 'flashcard' && (
                <div className={styles.verseBox}>
                  {revealed ? (
                    <p className={`${styles.verseText} text-serif`}>&ldquo;{currentVerse.text}&rdquo;</p>
                  ) : (
                    <div className={styles.hiddenPrompt}>
                      <span>Recite this verse from memory, then click to reveal.</span>
                    </div>
                  )}
                  <button className={styles.revealBtn} onClick={() => setRevealed(!revealed)}>
                    {revealed ? (
                      <><EyeOff size={14} style={{ marginRight: '5px', verticalAlign: 'middle' }} /> Hide Verse</>
                    ) : (
                      <><Eye size={14} style={{ marginRight: '5px', verticalAlign: 'middle' }} /> Reveal Verse</>
                    )}
                  </button>
                </div>
              )}

              {/* Mode 2: Hide Words */}
              {practiceMode === 'hide' && (
                <div className={styles.verseBox}>
                  <div className={styles.pctRow}>
                    <span className={styles.pctLabel}>Hide Amount:</span>
                    {[25, 50, 75, 100].map((pct) => (
                      <button
                        key={pct}
                        className={`${styles.pctBtn} ${hidePercent === pct ? styles.activePctBtn : ''}`}
                        onClick={() => setHidePercent(pct as any)}
                      >
                        {pct}%
                      </button>
                    ))}
                  </div>

                  <p className={`${styles.verseText} text-serif`}>
                    &ldquo;{revealed ? currentVerse.text : formatHideText(currentVerse.text)}&rdquo;
                  </p>

                  <button className={styles.revealBtn} onClick={() => setRevealed(!revealed)}>
                    {revealed ? (
                      <><EyeOff size={14} style={{ marginRight: '5px', verticalAlign: 'middle' }} /> Apply Hide Mask</>
                    ) : (
                      <><Eye size={14} style={{ marginRight: '5px', verticalAlign: 'middle' }} /> Reveal Full Verse</>
                    )}
                  </button>
                </div>
              )}

              {/* Mode 3: First Letter */}
              {practiceMode === 'firstLetter' && (
                <div className={styles.verseBox}>
                  <p className={`${styles.firstLetterText} text-serif`}>
                    {revealed ? `"${currentVerse.text}"` : formatFirstLetterText(currentVerse.text)}
                  </p>
                  <button className={styles.revealBtn} onClick={() => setRevealed(!revealed)}>
                    {revealed ? (
                      <><Type size={14} style={{ marginRight: '5px', verticalAlign: 'middle' }} /> Show First Letters Only</>
                    ) : (
                      <><Eye size={14} style={{ marginRight: '5px', verticalAlign: 'middle' }} /> Reveal Full Verse</>
                    )}
                  </button>
                </div>
              )}

              {/* Navigation Footer */}
              <div className={styles.cardFooter}>
                <button onClick={handlePrev} className={styles.navBtn}>
                  <ChevronLeft size={16} style={{ marginRight: '3px', verticalAlign: 'middle' }} /> Previous
                </button>
                <button onClick={handleNext} className={styles.navBtn}>
                  Next Verse <ChevronRight size={16} style={{ marginLeft: '3px', verticalAlign: 'middle' }} />
                </button>
              </div>
            </div>
          </div>

      </div>
    </>
  );
}
