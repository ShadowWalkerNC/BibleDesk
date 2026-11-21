'use client';

import { useState, useEffect, useCallback } from 'react';
import { authHeaders } from '@/lib/client-auth';
import type { BibleAnswer } from '@/types';

export interface UseBookmarkReturn {
  bookmarked: boolean;
  loading: boolean;
  toggle: () => Promise<void>;
}

const GUEST_BOOKMARKS_KEY = 'bibledesk_bookmarks_guest';

function loadGuestBookmarks(): Record<string, any>[] {
  if (typeof window === 'undefined') return [];
  try {
    const raw = localStorage.getItem(GUEST_BOOKMARKS_KEY);
    const parsed = raw ? JSON.parse(raw) : [];
    return Array.isArray(parsed) ? parsed : [];
  } catch {
    return [];
  }
}

function saveGuestBookmarks(list: Record<string, any>[]): void {
  if (typeof window === 'undefined') return;
  try {
    localStorage.setItem(GUEST_BOOKMARKS_KEY, JSON.stringify(list));
  } catch {}
}

export function useBookmark(answer: BibleAnswer | null, shareSlug: string | null): UseBookmarkReturn {
  const [bookmarked, setBookmarked] = useState(false);
  const [loading,    setLoading]    = useState(false);

  // Check current bookmark state on mount / answer change
  useEffect(() => {
    if (!answer?.id) { setBookmarked(false); return; }
    fetch(`/api/bookmarks?check=${encodeURIComponent(answer.id)}`, {
      headers: authHeaders(),
    })
      .then((r) => r.json())
      .then((d) => {
        if (d.guest) {
          const guestList = loadGuestBookmarks();
          setBookmarked(guestList.some((b) => (b.answerId || b.answer_id) === answer.id));
        } else {
          setBookmarked(!!d.bookmarked);
        }
      })
      .catch(() => {});
  }, [answer?.id]);

  const toggle = useCallback(async () => {
    if (!answer || !shareSlug || loading) return;
    setLoading(true);
    try {
      if (bookmarked) {
        const res = await fetch('/api/bookmarks', {
          method: 'DELETE',
          headers: { 'Content-Type': 'application/json', ...authHeaders() },
          body: JSON.stringify({ answerId: answer.id }),
        });
        if (res.ok) {
          const data = await res.json().catch(() => ({}));
          if (data.guest) {
            const filtered = loadGuestBookmarks().filter(
              (b) => (b.answerId || b.answer_id) !== answer.id
            );
            saveGuestBookmarks(filtered);
          }
          setBookmarked(false);
        }
      } else {
        const payload = {
          answerId:    answer.id,
          shareSlug,
          question:    answer.question,
          summary:     answer.summary ?? null,
          translation: answer.translation_used ?? null,
          confidence:  answer.confidence ?? null,
        };
        const res = await fetch('/api/bookmarks', {
          method: 'POST',
          headers: { 'Content-Type': 'application/json', ...authHeaders() },
          body: JSON.stringify(payload),
        });
        if (res.ok) {
          const data = await res.json().catch(() => ({}));
          if (data.guest) {
            const list = loadGuestBookmarks().filter(
              (b) => (b.answerId || b.answer_id) !== answer.id
            );
            list.unshift({ ...payload, created_at: new Date().toISOString() });
            saveGuestBookmarks(list);
          }
          setBookmarked(true);
        }
      }
    } catch {
      // non-fatal
    } finally {
      setLoading(false);
    }
  }, [answer, shareSlug, bookmarked, loading]);

  return { bookmarked, loading, toggle };
}
