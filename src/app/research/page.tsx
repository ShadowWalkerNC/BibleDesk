'use client';

import { useState, useEffect, useCallback, Suspense } from 'react';
import Link from 'next/link';
import { Sparkles, Bookmark, Folder, ArrowRight, Plus, X } from 'lucide-react';
import ResearchAssistant from '@/components/ResearchAssistant/ResearchAssistant';
import { authHeaders } from '@/lib/client-auth';
import styles from './page.module.css';

interface StudyNote {
  id: string;
  title: string;
  verseRef?: string;
  content: string;
}

interface StudyCollection {
  id: string;
  name: string;
  itemCount: number;
  description?: string;
}

function readLocalGuestNotes(): StudyNote[] {
  if (typeof window === 'undefined') return [];
  const items: StudyNote[] = [];
  try {
    for (let i = 0; i < localStorage.length; i++) {
      const k = localStorage.key(i);
      if (k && k.startsWith('biblenote:')) {
        const content = localStorage.getItem(k);
        if (content && content.trim()) {
          const rawRef = k.slice('biblenote:'.length);
          const parts = rawRef.split(':');
          const verseRef = parts.length >= 3 ? `${parts[0]} ${parts[1]}:${parts[2]}` : rawRef;
          items.push({
            id: `local_${rawRef}`,
            title: `${verseRef} Study Note`,
            verseRef,
            content: content.trim(),
          });
        }
      }
    }
  } catch {}
  return items;
}

function readLocalGuestCollections(): StudyCollection[] {
  if (typeof window === 'undefined') return [];
  try {
    const parsed = JSON.parse(localStorage.getItem('bibledesk_local_collections') || '[]');
    return Array.isArray(parsed) ? parsed : [];
  } catch {
    return [];
  }
}

function ResearchContent() {
  const [recentNotes, setRecentNotes] = useState<StudyNote[]>([]);
  const [collections, setCollections] = useState<StudyCollection[]>([]);
  const [showNewColl, setShowNewColl] = useState(false);
  const [newCollName, setNewCollName] = useState('');
  const [newCollDesc, setNewCollDesc] = useState('');
  const [creatingColl, setCreatingColl] = useState(false);

  const loadData = useCallback(() => {
    const headers = authHeaders();

    fetch('/api/notes', { headers })
      .then((res) => res.json())
      .then((data) => {
        const serverNotes: StudyNote[] = data.success && Array.isArray(data.notes) ? data.notes : [];
        if (serverNotes.length > 0) {
          setRecentNotes(serverNotes.slice(0, 5));
        } else {
          setRecentNotes(readLocalGuestNotes().slice(0, 5));
        }
      })
      .catch(() => {
        setRecentNotes(readLocalGuestNotes().slice(0, 5));
      });

    fetch('/api/collections', { headers })
      .then((res) => res.json())
      .then((data) => {
        const serverColls: StudyCollection[] =
          data.success && Array.isArray(data.collections) ? data.collections : [];
        if (serverColls.length > 0) {
          setCollections(serverColls);
        } else {
          setCollections(readLocalGuestCollections());
        }
      })
      .catch(() => {
        setCollections(readLocalGuestCollections());
      });
  }, []);

  useEffect(() => {
    loadData();
  }, [loadData]);

  async function handleCreateCollection(e: React.FormEvent) {
    e.preventDefault();
    const trimmedName = newCollName.trim();
    if (!trimmedName) return;
    setCreatingColl(true);
    try {
      const res = await fetch('/api/collections', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json', ...authHeaders() },
        body: JSON.stringify({
          name: trimmedName,
          description: newCollDesc.trim() || undefined,
          color: '#b58414',
        }),
      });
      if (res.ok) {
        setNewCollName('');
        setNewCollDesc('');
        setShowNewColl(false);
        loadData();
        return;
      }
      // Local guest fallback when unauthenticated in cloud production
      if (typeof window !== 'undefined') {
        const current = readLocalGuestCollections();
        const created: StudyCollection = {
          id: `local_coll_${Date.now()}`,
          name: trimmedName,
          description: newCollDesc.trim() || undefined,
          itemCount: 0,
        };
        const updated = [created, ...current];
        localStorage.setItem('bibledesk_local_collections', JSON.stringify(updated));
        setCollections(updated);
        setNewCollName('');
        setNewCollDesc('');
        setShowNewColl(false);
      }
    } finally {
      setCreatingColl(false);
    }
  }

  return (
    <div className={styles.container}>
      <header className={styles.header}>
        <div className={styles.eyebrow}>
          <Sparkles size={16} />
          <span>Scholarly Theological Workbench</span>
        </div>
        <h1 className={styles.title}>
          Biblical Research Assistant
        </h1>
        <p className={styles.subtitle}>
          Investigate scriptures across five hermeneutical dimensions: Biblical textual foundation, historical horizon, Greek/Hebrew lexicons, systematic theology, and practical application.
        </p>
      </header>

      {/* Main Research Assistant Component */}
      <ResearchAssistant
        collections={collections}
        onCollectionUpdated={loadData}
        onSaveToNotes={loadData}
      />

      {/* Saved Notes & Collections Row */}
      <div className={styles.cardsGrid}>
        {/* Recent Notes */}
        <div className={styles.sideCard}>
          <div className={styles.cardHeader}>
            <Bookmark size={18} />
            <h3>Recent Study Notes</h3>
          </div>

          {recentNotes.length === 0 ? (
            <div className={styles.emptyCardState}>
              <p className={styles.emptyText}>
                No study notes saved yet. Highlighting verses in the reader or saving scholarly findings will catalog your notes here.
              </p>
              <Link href="/bible" className={styles.emptyActionLink}>
                <span>Open Study Desk</span>
                <ArrowRight size={14} />
              </Link>
            </div>
          ) : (
            <div className={styles.itemsList}>
              {recentNotes.map((n) => (
                <div key={n.id} className={styles.noteItem}>
                  <div className={styles.itemTop}>
                    <strong className={styles.itemTitle}>{n.title}</strong>
                    {n.verseRef && <span className={styles.itemRef}>{n.verseRef}</span>}
                  </div>
                  <p className={styles.itemDesc}>
                    {n.content.slice(0, 120)}{n.content.length > 120 ? '...' : ''}
                  </p>
                </div>
              ))}
            </div>
          )}
        </div>

        {/* Collections */}
        <div className={styles.sideCard}>
          <div className={styles.cardHeader} style={{ justifyContent: 'space-between' }}>
            <div style={{ display: 'flex', alignItems: 'center', gap: '0.5rem' }}>
              <Folder size={18} />
              <h3>Thematic Collections</h3>
            </div>
            <button
              type="button"
              onClick={() => setShowNewColl((v) => !v)}
              style={{
                display: 'inline-flex',
                alignItems: 'center',
                gap: '4px',
                padding: '4px 10px',
                borderRadius: '6px',
                border: '1px solid rgba(181, 132, 20, 0.35)',
                background: 'rgba(181, 132, 20, 0.1)',
                color: 'var(--gold-700, #966c0e)',
                fontSize: '0.78rem',
                fontWeight: 600,
                cursor: 'pointer',
              }}
            >
              {showNewColl ? <X size={13} /> : <Plus size={13} />}
              <span>{showNewColl ? 'Cancel' : 'New Collection'}</span>
            </button>
          </div>

          {showNewColl && (
            <form
              onSubmit={handleCreateCollection}
              style={{
                display: 'flex',
                flexDirection: 'column',
                gap: '0.5rem',
                padding: '0.75rem',
                marginBottom: '0.75rem',
                borderRadius: '8px',
                background: 'rgba(181, 132, 20, 0.06)',
                border: '1px solid rgba(181, 132, 20, 0.25)',
              }}
            >
              <input
                type="text"
                required
                placeholder="Collection name (e.g. Covenants & Grace)"
                value={newCollName}
                onChange={(e) => setNewCollName(e.target.value)}
                style={{
                  padding: '0.45rem 0.65rem',
                  borderRadius: '6px',
                  border: '1px solid rgba(181, 132, 20, 0.3)',
                  fontSize: '0.85rem',
                }}
              />
              <input
                type="text"
                placeholder="Optional description..."
                value={newCollDesc}
                onChange={(e) => setNewCollDesc(e.target.value)}
                style={{
                  padding: '0.45rem 0.65rem',
                  borderRadius: '6px',
                  border: '1px solid rgba(181, 132, 20, 0.2)',
                  fontSize: '0.82rem',
                }}
              />
              <button
                type="submit"
                disabled={creatingColl || !newCollName.trim()}
                style={{
                  alignSelf: 'flex-end',
                  padding: '0.4rem 0.85rem',
                  borderRadius: '6px',
                  border: 'none',
                  background: 'var(--gold-600, #b58414)',
                  color: '#ffffff',
                  fontSize: '0.82rem',
                  fontWeight: 600,
                  cursor: 'pointer',
                }}
              >
                {creatingColl ? 'Creating…' : 'Create Collection'}
              </button>
            </form>
          )}

          {collections.length === 0 ? (
            <div className={styles.emptyCardState}>
              <p className={styles.emptyText}>
                No thematic collections created yet. Click &ldquo;New Collection&rdquo; above or load the starter workspace.
              </p>
              <Link href="/system" className={styles.emptyActionLink}>
                <span>Load Starter Workspace</span>
                <ArrowRight size={14} />
              </Link>
            </div>
          ) : (
            <div className={styles.itemsList}>
              {collections.map((c) => (
                <div key={c.id} className={styles.noteItem}>
                  <div className={styles.itemTop}>
                    <strong className={styles.itemTitle}>{c.name}</strong>
                    <span className={styles.itemBadge}>
                      {c.itemCount} items
                    </span>
                  </div>
                  {c.description && (
                    <p className={styles.itemDesc}>
                      {c.description}
                    </p>
                  )}
                </div>
              ))}
            </div>
          )}
        </div>
      </div>
    </div>
  );
}

export default function ResearchPage() {
  return (
    <Suspense fallback={<div style={{ padding: '3rem', textAlign: 'center' }}>Loading Research Workbench…</div>}>
      <ResearchContent />
    </Suspense>
  );
}
