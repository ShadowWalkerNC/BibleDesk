'use client';

import { useState, useEffect } from 'react';
import {
  Search,
  Sparkles,
  BookOpen,
  Landmark,
  Languages,
  Church,
  Heart,
  ExternalLink,
  BookmarkPlus,
  FolderPlus,
  HelpCircle,
  Check,
  AlertCircle,
  Download,
  Printer,
  Copy,
} from 'lucide-react';
import { useToast } from '@/components/Toast/Toast';
import { authHeaders, getAuthToken } from '@/lib/client-auth';
import { BIBLE_BOOKS } from '@/lib/books';
import type { FiveDimensionEvidence, ConfidenceAssessment, SourceCitation } from '@/lib/evidence';
import styles from './ResearchAssistant.module.css';

interface CollectionOption {
  id: string;
  name: string;
}

interface ResearchAssistantProps {
  initialVerseRef?: string;
  onSaveToNotes?: (finding: any) => void;
  collections?: CollectionOption[];
  onCollectionUpdated?: () => void;
}

const SUGGESTED_QUERIES = [
  'Historical background and meaning of Logos in John 1:1',
  'Cultural context of the Samaritan woman at Jacob\'s well in John 4',
  'What did Jesus mean by "born again" (anōthen) in John 3:3?',
  'Old Testament sacrificial imagery connected to Hebrews 9',
  'Meaning of "faith" (pistis) and works in James 2 vs Romans 4',
];

const DIMENSION_TABS = [
  { key: 'scripture', label: '1. Scripture', icon: BookOpen },
  { key: 'historical', label: '2. Historical', icon: Landmark },
  { key: 'original_language', label: '3. Original Language', icon: Languages },
  { key: 'theological', label: '4. Theological', icon: Church },
  { key: 'practical', label: '5. Practical', icon: Heart },
] as const;

export default function ResearchAssistant({
  initialVerseRef,
  onSaveToNotes,
  collections: propCollections,
  onCollectionUpdated,
}: ResearchAssistantProps) {
  const toast = useToast();
  const [query, setQuery] = useState('');
  const [verseRef, setVerseRef] = useState(initialVerseRef || '');
  const [isLoading, setIsLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [availableCollections, setAvailableCollections] = useState<CollectionOption[]>(propCollections || []);
  const [selectedCollectionId, setSelectedCollectionId] = useState<string>('');

  useEffect(() => {
    if (initialVerseRef) {
      setVerseRef(initialVerseRef);
    }
  }, [initialVerseRef]);

  useEffect(() => {
    if (propCollections) {
      setAvailableCollections(propCollections);
      if (propCollections.length > 0 && !selectedCollectionId) {
        setSelectedCollectionId(propCollections[0].id);
      }
      return;
    }
    fetch('/api/collections', { headers: authHeaders() })
      .then((r) => r.json())
      .then((data) => {
        if (data.success && Array.isArray(data.collections) && data.collections.length > 0) {
          setAvailableCollections(data.collections);
          setSelectedCollectionId(data.collections[0].id);
        } else if (typeof window !== 'undefined') {
          try {
            const localCols = JSON.parse(localStorage.getItem('bibledesk_local_collections') || '[]');
            if (Array.isArray(localCols) && localCols.length > 0) {
              setAvailableCollections(localCols);
              setSelectedCollectionId(localCols[0].id);
            }
          } catch {}
        }
      })
      .catch(() => {});
  }, [propCollections, selectedCollectionId]);

  const [activeTab, setActiveTab] = useState<keyof FiveDimensionEvidence>('scripture');
  const [showDerivation, setShowDerivation] = useState(false);
  const [savedNote, setSavedNote] = useState(false);
  const [savedCollection, setSavedCollection] = useState(false);

  // Result state
  const [finding, setFinding] = useState<{
    id: string;
    query: string;
    verseRef?: string;
    summary: string;
    dimensions: FiveDimensionEvidence;
    confidence: 'high' | 'medium' | 'low';
    confidenceScore: number;
    confidenceDerivation: ConfidenceAssessment;
    sources: SourceCitation[];
  } | null>(null);

  function buildAuthOnlyHeaders(): Record<string, string> {
    const headers: Record<string, string> = { 'Content-Type': 'application/json' };
    const token = getAuthToken();
    if (token) headers['Authorization'] = `Bearer ${token}`;
    return headers;
  }

  function buildAiHeaders(): Record<string, string> {
    const headers = buildAuthOnlyHeaders();
    if (typeof window !== 'undefined') {
      const geminiKey = localStorage.getItem('bibledesk_gemini_key');
      const museKey = localStorage.getItem('bibledesk_muse_key');
      if (geminiKey) headers['x-gemini-api-key'] = geminiKey;
      if (museKey) headers['x-muse-api-key'] = museKey;
    }
    return headers;
  }

  async function handleSearch(searchQuery?: string) {
    const q = (searchQuery || query).trim();
    if (!q) return;

    setIsLoading(true);
    setError(null);
    setSavedNote(false);
    setSavedCollection(false);

    try {
      const res = await fetch('/api/research', {
        method: 'POST',
        headers: buildAiHeaders(),
        body: JSON.stringify({
          query: q,
          verseRef: verseRef.trim() || undefined,
        }),
      });

      const data = await res.json();
      if (!res.ok || !data.success) {
        throw new Error(data.error || 'Research failed to complete');
      }

      setFinding(data.finding);
      setActiveTab('scripture');
    } catch (err: any) {
      console.error('Research error:', err);
      setError(err.message || 'An error occurred during research');
      toast('Research query failed. Please try again.', 'error');
    } finally {
      setIsLoading(false);
    }
  }

  async function handleSaveNote() {
    if (!finding) return;
    const noteContent = `${finding.summary}\n\nKey Finding (${finding.confidence.toUpperCase()} Confidence):\n${finding.dimensions[activeTab].content}`;
    const trimmedRef = finding.verseRef?.trim() || '';
    const refMatch = trimmedRef.match(/^((?:[1-3]\s+)?[A-Za-z\s]+?)\s+(\d+):(\d+)$/);
    let targetRef = `Research:${finding.id}`;
    let apiVerseRef = trimmedRef || 'Research';
    if (refMatch) {
      const rawBook = refMatch[1].trim().replace(/^psalm$/i, 'Psalms');
      const canonicalBook =
        BIBLE_BOOKS.find((b) => b.name.toLowerCase() === rawBook.toLowerCase())?.name ?? rawBook;
      targetRef = `${canonicalBook}:${refMatch[2]}:${refMatch[3]}`;
      apiVerseRef = `${canonicalBook} ${refMatch[2]}:${refMatch[3]}`;
    } else if (trimmedRef) {
      const normalized = trimmedRef.replace(/^psalm(?=\s|$)/i, 'Psalms');
      targetRef = normalized;
      apiVerseRef = normalized;
    }

    // Always persist locally for offline/guest resilience
    if (typeof window !== 'undefined') {
      try {
        localStorage.setItem(`biblenote:${targetRef}`, noteContent);
      } catch {}
    }

    try {
      const res = await fetch('/api/notes', {
        method: 'POST',
        headers: buildAuthOnlyHeaders(),
        body: JSON.stringify({
          verseRef: apiVerseRef,
          title: `Research: ${finding.query.slice(0, 50)}`,
          content: noteContent,
          tags: ['research', 'scholarly', finding.confidence],
        }),
      });

      if (res.ok || res.status === 401) {
        setSavedNote(true);
        toast('Saved to Personal Study Notes!');
        if (onSaveToNotes) onSaveToNotes(finding);
        if (onCollectionUpdated) onCollectionUpdated();
      } else {
        toast('Could not save note', 'error');
      }
    } catch {
      setSavedNote(true);
      toast('Saved to local Study Notes!');
      if (onSaveToNotes) onSaveToNotes(finding);
      if (onCollectionUpdated) onCollectionUpdated();
    }
  }

  async function handleAddToCollection() {
    if (!finding) return;
    try {
      const headers = buildAuthOnlyHeaders();
      let targetCollectionId = selectedCollectionId;

      if (!targetCollectionId) {
        const createRes = await fetch('/api/collections', {
          method: 'POST',
          headers,
          body: JSON.stringify({
            name: 'Saved Research',
            description: '5-Dimension Theological Research Findings',
            color: '#b58414',
          }),
        });
        if (createRes.ok) {
          const createdData = await createRes.json();
          if (createdData.collection?.id) {
            targetCollectionId = createdData.collection.id;
            setSelectedCollectionId(targetCollectionId);
            setAvailableCollections((prev) => [createdData.collection, ...prev]);
          }
        }
      }

      if (targetCollectionId) {
        const res = await fetch('/api/collections', {
          method: 'POST',
          headers,
          body: JSON.stringify({
            action: 'add_item',
            collectionId: targetCollectionId,
            itemType: 'research',
            itemRef: finding.id,
            notes: finding.summary,
          }),
        });

        if (res.ok) {
          setSavedCollection(true);
          toast('Added to Study Collection!');
          if (onCollectionUpdated) onCollectionUpdated();
          return;
        }

        // If targetCollectionId did not belong to this user (e.g. stale ID), create a fresh user collection
        if (res.status === 403 || res.status === 404) {
          const createRes = await fetch('/api/collections', {
            method: 'POST',
            headers,
            body: JSON.stringify({
              name: 'Saved Research',
              description: '5-Dimension Theological Research Findings',
              color: '#b58414',
            }),
          });
          if (createRes.ok) {
            const createdData = await createRes.json();
            const freshId = createdData.collection?.id;
            if (freshId) {
              setSelectedCollectionId(freshId);
              setAvailableCollections((prev) => [createdData.collection, ...prev]);
              const retryRes = await fetch('/api/collections', {
                method: 'POST',
                headers,
                body: JSON.stringify({
                  action: 'add_item',
                  collectionId: freshId,
                  itemType: 'research',
                  itemRef: finding.id,
                  notes: finding.summary,
                }),
              });
              if (retryRes.ok) {
                setSavedCollection(true);
                toast('Created "Saved Research" Collection and added finding!');
                if (onCollectionUpdated) onCollectionUpdated();
                return;
              }
            }
          }
        }
      }

      // Local guest fallback when unauthenticated in cloud production
      if (typeof window !== 'undefined') {
        const raw = localStorage.getItem('bibledesk_local_collections') || '[]';
        const localCols: Array<{ id: string; name: string; description?: string; itemCount: number }> = JSON.parse(raw);
        let targetCol = localCols.find((c) => c.id === targetCollectionId) || localCols[0];
        if (!targetCol) {
          targetCol = {
            id: 'local_coll_research',
            name: 'Saved Research',
            description: '5-Dimension Theological Research Findings',
            itemCount: 1,
          };
          localCols.push(targetCol);
        } else {
          targetCol.itemCount = (targetCol.itemCount || 0) + 1;
        }
        localStorage.setItem('bibledesk_local_collections', JSON.stringify(localCols));
        setSavedCollection(true);
        toast('Added to local Study Collection!');
        if (onCollectionUpdated) onCollectionUpdated();
      }
    } catch {
      toast('Could not add to collection', 'error');
    }
  }

  function handleExportMarkdown() {
    if (!finding) return;
    const dateStr = new Date().toISOString().split('T')[0];
    const md = [
      '---',
      `title: "Theological Research: ${finding.query}"`,
      `date: ${dateStr}`,
      `confidence: ${finding.confidence}`,
      `score: ${finding.confidenceScore}`,
      'tags: [bibledesk, research, theology, scripture]',
      '---',
      '',
      `# ${finding.query}`,
      '',
      `> **Executive Synthesis:** ${finding.summary}`,
      '',
      `**Confidence Score:** ${Math.round((finding.confidenceScore || 1) * 100)}% (${finding.confidence.toUpperCase()})  `,
      `*Rationale:* ${finding.confidenceDerivation?.rationale || 'Evidence grounded across 5 hermeneutical dimensions'}`,
      '',
      '---',
      '',
      '## 1. 📖 Scripture Analysis',
      finding.dimensions.scripture?.content || '',
      '',
      finding.dimensions.scripture?.key_points?.length
        ? '### Key Insights\n' + finding.dimensions.scripture.key_points.map((kp: string) => `- ${kp}`).join('\n')
        : '',
      '',
      finding.dimensions.scripture?.citations?.length
        ? '### Citations\n' + finding.dimensions.scripture.citations.map((c: string) => `- [[${c}]]`).join('\n')
        : '',
      '',
      '## 2. 🏛️ Historical & Cultural Horizon',
      finding.dimensions.historical?.content || '',
      '',
      '## 3. 🔤 Original Language & Lexicon (Hebrew / Greek)',
      finding.dimensions.original_language?.content || '',
      '',
      '## 4. ✝️ Theological Traditions & Coherence',
      finding.dimensions.theological?.content || '',
      '',
      '## 5. 🌱 Practical Discipleship & Study Prompts',
      finding.dimensions.practical?.content || '',
      '',
      '---',
      '',
      '## 📚 Literature Sources',
      finding.sources?.length
        ? finding.sources.map((s: any) => `- [${s.title}](${s.url})${s.snippet ? `: *${s.snippet}*` : ''}`).join('\n')
        : '*(Direct primary scriptural and lexical corpus)*',
      '',
      '---',
      '*Exported from BibleDesk (https://bibledesk.up.railway.app)*',
    ].join('\n');

    const blob = new Blob([md], { type: 'text/markdown;charset=utf-8' });
    const url = URL.createObjectURL(blob);
    const link = document.createElement('a');
    const safeTitle = finding.query.toLowerCase().replace(/[^a-z0-9]+/g, '-').slice(0, 40);
    link.href = url;
    link.download = `bibledesk-${safeTitle}.md`;
    link.click();
    URL.revokeObjectURL(url);
    toast('Downloaded Obsidian-compatible Markdown!');
  }

  function handleCopyFormatted() {
    if (!finding) return;
    const text = [
      `THEOLOGICAL RESEARCH: ${finding.query}`,
      `Confidence: ${finding.confidence.toUpperCase()} (${Math.round((finding.confidenceScore || 1) * 100)}%)`,
      '',
      `Executive Summary: ${finding.summary}`,
      '',
      `1. SCRIPTURE: ${finding.dimensions.scripture?.content || ''}`,
      `2. HISTORICAL: ${finding.dimensions.historical?.content || ''}`,
      `3. ORIGINAL LANGUAGE: ${finding.dimensions.original_language?.content || ''}`,
      `4. THEOLOGICAL: ${finding.dimensions.theological?.content || ''}`,
      `5. PRACTICAL: ${finding.dimensions.practical?.content || ''}`,
      '',
      `Citations: ${(finding.dimensions.scripture?.citations || []).join(', ')}`,
      'Grounded via BibleDesk — https://bibledesk.up.railway.app',
    ].join('\n\n');

    navigator.clipboard.writeText(text);
    toast('Copied formatted study finding with citations to clipboard!');
  }

  function handlePrint() {
    window.print();
  }

  return (
    <div className={styles.container} role="region" aria-label="Research Assistant">
      <div className={styles.headerRow}>
        <div className={styles.titleArea}>
          <Sparkles size={22} className={styles.titleIcon} />
          <div>
            <h2 className={styles.title}>Theological Research Assistant</h2>
            <div className={styles.subtitle}>
              Evidence-based scholarship scored across 5 hermeneutical dimensions with verified sources.
            </div>
          </div>
        </div>
      </div>

      <form
        className={styles.searchForm}
        onSubmit={(e) => {
          e.preventDefault();
          handleSearch();
        }}
      >
        <div className={styles.inputGroup}>
          <input
            type="text"
            className={styles.input}
            placeholder="Ask a scholarly or theological question (e.g. Logos background, historical context)..."
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            disabled={isLoading}
          />
          <button type="submit" className={styles.searchBtn} disabled={isLoading || !query.trim()}>
            <Search size={16} />
            <span>{isLoading ? 'Synthesizing evidence…' : 'Investigate Question'}</span>
          </button>
        </div>

        <div className={styles.chipsRow}>
          <span className={styles.chipsLabel}>Suggested:</span>
          {SUGGESTED_QUERIES.map((sq, i) => (
            <button
              key={i}
              type="button"
              className={styles.chip}
              onClick={() => {
                setQuery(sq);
                handleSearch(sq);
              }}
              disabled={isLoading}
            >
              {sq}
            </button>
          ))}
        </div>
      </form>

      {isLoading && (
        <div className={styles.loadingBox}>
          <div className={styles.spinner} />
          <div style={{ fontSize: '0.92rem', color: 'var(--text-secondary, #574d3b)', fontWeight: 600 }}>
            Gathering literature &amp; computing 5-dimension confidence rating…
          </div>
        </div>
      )}

      {error && (
        <div style={{ padding: '1rem', background: '#fee2e2', color: '#991b1b', borderRadius: '8px', fontSize: '0.9rem', display: 'flex', alignItems: 'center', justifyContent: 'space-between' }}>
          <div>
            <AlertCircle size={16} style={{ display: 'inline', marginRight: '0.4rem', verticalAlign: 'middle' }} />
            <span>{error}</span>
          </div>
          <button
            type="button"
            onClick={() => handleSearch()}
            style={{ padding: '4px 10px', background: '#ffffff', border: '1px solid #f87171', borderRadius: '6px', fontSize: '0.82rem', fontWeight: 600, color: '#991b1b', cursor: 'pointer' }}
          >
            Retry Investigation
          </button>
        </div>
      )}

      {finding && (
        <div className={styles.resultCard}>
          <div className={styles.resultMetaRow}>
            <div>
              <strong style={{ fontSize: '1.05rem', color: 'var(--text-primary, #1e1913)' }}>
                {finding.query}
              </strong>
              {finding.verseRef && (
                <div style={{ fontSize: '0.84rem', color: 'var(--gold-700, #966c0e)', fontWeight: 600 }}>
                  Passage Anchor: {finding.verseRef}
                </div>
              )}
            </div>

            <button
              type="button"
              className={`${styles.confidenceBadge} ${
                styles[`confidence${finding.confidence.charAt(0).toUpperCase() + finding.confidence.slice(1)}` as keyof typeof styles]
              }`}
              onClick={() => setShowDerivation(!showDerivation)}
              title="Click to view confidence rating derivation"
            >
              <span>{finding.confidenceDerivation?.label || `${finding.confidence.toUpperCase()} Confidence`}</span>
              <HelpCircle size={14} />
            </button>
          </div>

          {/* Derivation Popover */}
          {showDerivation && finding.confidenceDerivation && (
            <div className={styles.derivationPopover}>
              <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
                <strong style={{ fontSize: '0.9rem', color: 'var(--text-primary, #1e1913)' }}>
                  How this {finding.confidenceDerivation.label} was derived:
                </strong>
                <span style={{ fontSize: '0.82rem', fontWeight: 700, color: 'var(--gold-700, #966c0e)' }}>
                  Composite Score: {Math.round(finding.confidenceDerivation.score * 100)}%
                </span>
              </div>
              <p style={{ fontSize: '0.85rem', color: 'var(--text-secondary, #574d3b)', margin: '0.5rem 0' }}>
                {finding.confidenceDerivation.rationale}
              </p>

              <div className={styles.factorsList}>
                <div className={styles.factorItem}>
                  <span>Scripture Grounding (30% weight)</span>
                  <div className={styles.factorBar}>
                    <div
                      className={styles.factorFill}
                      style={{ width: `${(finding.confidenceDerivation.factorScores.scriptureGrounding || 0) * 100}%` }}
                    />
                  </div>
                </div>
                <div className={styles.factorItem}>
                  <span>Lexical &amp; Original Language (20% weight)</span>
                  <div className={styles.factorBar}>
                    <div
                      className={styles.factorFill}
                      style={{ width: `${(finding.confidenceDerivation.factorScores.lexicalBacking || 0) * 100}%` }}
                    />
                  </div>
                </div>
                <div className={styles.factorItem}>
                  <span>Historical &amp; Cultural Horizon (20% weight)</span>
                  <div className={styles.factorBar}>
                    <div
                      className={styles.factorFill}
                      style={{ width: `${(finding.confidenceDerivation.factorScores.historicalContext || 0) * 100}%` }}
                    />
                  </div>
                </div>
                <div className={styles.factorItem}>
                  <span>Theological Coherence (15% weight)</span>
                  <div className={styles.factorBar}>
                    <div
                      className={styles.factorFill}
                      style={{ width: `${(finding.confidenceDerivation.factorScores.theologicalCoherence || 0) * 100}%` }}
                    />
                  </div>
                </div>
                <div className={styles.factorItem}>
                  <span>Source Traceability (15% weight)</span>
                  <div className={styles.factorBar}>
                    <div
                      className={styles.factorFill}
                      style={{ width: `${(finding.confidenceDerivation.factorScores.sourceTraceability || 0) * 100}%` }}
                    />
                  </div>
                </div>
              </div>
            </div>
          )}

          <div className={styles.summaryBox}>
            <strong>Executive Synthesis:</strong> {finding.summary}
          </div>

          {/* 5-Dimension Tabs */}
          <div className={styles.dimensionTabs} role="tablist">
            {DIMENSION_TABS.map((tab) => {
              const Icon = tab.icon;
              const isActive = activeTab === tab.key;
              return (
                <button
                  key={tab.key}
                  type="button"
                  role="tab"
                  aria-selected={isActive}
                  className={`${styles.dimTab} ${isActive ? styles.dimTabActive : ''}`}
                  onClick={() => setActiveTab(tab.key)}
                >
                  <Icon size={14} style={{ display: 'inline', marginRight: '0.35rem', verticalAlign: 'middle' }} />
                  {tab.label}
                </button>
              );
            })}
          </div>

          {/* Dimension Content */}
          {finding.dimensions[activeTab] && (
            <div className={styles.dimContent}>
              <div className={styles.dimTitle}>{finding.dimensions[activeTab].title}</div>
              <div className={styles.dimBody}>{finding.dimensions[activeTab].content}</div>

              {finding.dimensions[activeTab].key_points?.length > 0 && (
                <ul className={styles.keyPoints}>
                  {finding.dimensions[activeTab].key_points.map((kp, i) => (
                    <li key={i}>{kp}</li>
                  ))}
                </ul>
              )}

              {finding.dimensions[activeTab].citations?.length > 0 && (
                <div className={styles.citationsRow}>
                  <span>Citations:</span>
                  {finding.dimensions[activeTab].citations.map((c, i) => (
                    <span key={i} className={styles.citationTag}>
                      {c}
                    </span>
                  ))}
                </div>
              )}
            </div>
          )}

          {/* Traceable Sources */}
          {finding.sources?.length > 0 && (
            <div className={styles.sourcesSection}>
              <div className={styles.sourcesTitle}>Verified &amp; Traceable Literature Sources</div>
              <div className={styles.sourcesList}>
                {finding.sources.map((s, i) => (
                  <a
                    key={i}
                    href={s.url}
                    target="_blank"
                    rel="noopener noreferrer"
                    className={styles.sourceItem}
                  >
                    <ExternalLink size={15} style={{ flexShrink: 0, marginTop: '2px', color: 'var(--gold-600, #b58414)' }} />
                    <div>
                      <div className={styles.sourceItemTitle}>{s.title}</div>
                      {s.snippet && <div style={{ fontSize: '0.82rem', color: 'var(--text-secondary, #6b6355)', marginTop: '0.2rem' }}>{s.snippet}</div>}
                      <div className={styles.sourceItemUrl}>{s.url}</div>
                    </div>
                  </a>
                ))}
              </div>
            </div>
          )}

          {/* Action Row */}
          <div className={styles.actionsRow}>
            <button
              type="button"
              className={styles.actionBtn}
              onClick={handleSaveNote}
              disabled={savedNote}
            >
              {savedNote ? <Check size={14} color="#0b7a54" /> : <BookmarkPlus size={14} />}
              <span>{savedNote ? 'Saved in Notes' : 'Save to Study Notes'}</span>
            </button>

            {availableCollections.length > 0 && (
              <select
                value={selectedCollectionId}
                onChange={(e) => setSelectedCollectionId(e.target.value)}
                disabled={savedCollection}
                aria-label="Select Study Collection"
                style={{
                  padding: '0.45rem 0.65rem',
                  borderRadius: '6px',
                  border: '1px solid rgba(181, 132, 20, 0.35)',
                  background: '#ffffff',
                  color: 'var(--text-primary, #1e1913)',
                  fontSize: '0.82rem',
                }}
              >
                {availableCollections.map((c) => (
                  <option key={c.id} value={c.id}>
                    {c.name}
                  </option>
                ))}
              </select>
            )}

            <button
              type="button"
              className={styles.actionBtn}
              onClick={handleAddToCollection}
              disabled={savedCollection}
            >
              {savedCollection ? <Check size={14} color="#0b7a54" /> : <FolderPlus size={14} />}
              <span>{savedCollection ? 'Added to Collection' : 'Add to Collection'}</span>
            </button>

            <button
              type="button"
              className={styles.actionBtn}
              onClick={handleExportMarkdown}
              title="Download Obsidian-ready Markdown with backlinks"
            >
              <Download size={14} />
              <span>Export .MD</span>
            </button>

            <button
              type="button"
              className={styles.actionBtn}
              onClick={handleCopyFormatted}
              title="Copy formatted 5-dimension research and citations to clipboard"
            >
              <Copy size={14} />
              <span>Copy</span>
            </button>

            <button
              type="button"
              className={styles.actionBtn}
              onClick={handlePrint}
              title="Print clean study sheet or save as PDF"
            >
              <Printer size={14} />
              <span>Print / PDF</span>
            </button>
          </div>
        </div>
      )}
    </div>
  );
}
