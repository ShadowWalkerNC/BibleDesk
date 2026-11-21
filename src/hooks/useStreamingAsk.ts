'use client';

import { useState, useCallback } from 'react';
import type { BibleAnswer, TranslationId } from '@/types';

export interface StageProgress {
  stage: number;
  name: string;
  duration_ms: number;
}

export interface RateLimitInfo {
  remaining: number;
  limit: number;
}

export type StreamStatus = 'idle' | 'loading' | 'done' | 'error';

export interface StreamingAskState {
  status: StreamStatus;
  stages: StageProgress[];
  answer: BibleAnswer | null;
  shareSlug: string | null;
  error: string | null;
  rateLimit: RateLimitInfo | null;
}

export interface UseStreamingAskReturn extends StreamingAskState {
  ask: (question: string, translation: TranslationId, isNonAI?: boolean) => void;
  retry: () => void;
}

/** Read the JWT token from localStorage (set by the login flow). */
function getStoredToken(): string | null {
  if (typeof window === 'undefined') return null;
  return localStorage.getItem('bibledesk_token');
}

export function useStreamingAsk(): UseStreamingAskReturn {
  const [state, setState] = useState<StreamingAskState>({
    status: 'idle',
    stages: [],
    answer: null,
    shareSlug: null,
    error: null,
    rateLimit: null,
  });

  const [lastQ, setLastQ] = useState('');
  const [lastT, setLastT] = useState<TranslationId>('web');
  const [lastIsNonAI, setLastIsNonAI] = useState(false);

  const ask = useCallback((question: string, translation: TranslationId, isNonAI = false) => {
    setLastQ(question);
    setLastT(translation);
    setLastIsNonAI(isNonAI);

    setState((prev) => ({
      status: 'loading',
      stages: [],
      answer: null,
      shareSlug: null,
      error: null,
      rateLimit: prev.rateLimit,
    }));

    if (isNonAI) {
      fetch('/api/search/direct', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ query: question, translation }),
      })
        .then((res) => res.json())
        .then((data) => {
          if (data.success && data.answer) {
            setState((s) => ({
              ...s,
              status: 'done',
              answer: data.answer,
            }));
          } else {
            setState((s) => ({
              ...s,
              status: 'error',
              error: data.error || 'Failed to complete direct concordance search.',
            }));
          }
        })
        .catch(() => {
          setState((s) => ({
            ...s,
            status: 'error',
            error: 'Failed to complete direct concordance search.',
          }));
        });
      return;
    }

    // AI Streaming Mode — attach JWT Bearer token if logged in
    (async () => {
      try {
        const token = getStoredToken();
        const userGeminiKey = typeof window !== 'undefined' ? localStorage.getItem('bibledesk_gemini_key') : null;
        const userMuseKey = typeof window !== 'undefined' ? localStorage.getItem('bibledesk_muse_key') : null;
        const headers: Record<string, string> = { 'Content-Type': 'application/json' };

        if (token) {
          headers['Authorization'] = `Bearer ${token}`;
        }
        if (userGeminiKey) {
          headers['x-gemini-api-key'] = userGeminiKey;
        }
        if (userMuseKey) {
          headers['x-muse-api-key'] = userMuseKey;
        }

        const res = await fetch('/api/ask/stream', {
          method: 'POST',
          headers,
          body: JSON.stringify({ question, translation }),
        });

        if (res.status === 401) {
          setState((s) => ({
            ...s,
            status: 'error',
            error: 'Please sign in or enter a free Gemini API key to use the 5-Dimension AI Study Assistant.',
          }));
          return;
        }

        if (!res.ok || !res.body) {
          setState((s) => ({ ...s, status: 'error', error: 'Server error. Please try again.' }));
          return;
        }

        const reader  = res.body.getReader();
        const decoder = new TextDecoder();
        let buffer = '';

        while (true) {
          const { done, value } = await reader.read();
          if (done) break;

          buffer += decoder.decode(value, { stream: true });
          const parts = buffer.split('\n\n');
          buffer = parts.pop() ?? '';

          for (const part of parts) {
            const eventMatch = part.match(/^event: (\w+)/);
            const dataMatch  = part.match(/^data: (.+)$/m);
            if (!eventMatch || !dataMatch) continue;

            const eventType = eventMatch[1];
            let payload: unknown;
            try { payload = JSON.parse(dataMatch[1]); } catch { continue; }

            switch (eventType) {
              case 'stage': {
                const p = payload as StageProgress;
                setState((s) => ({ ...s, stages: [...s.stages, p] }));
                break;
              }
              case 'answer': {
                const p = payload as any;
                const ans: BibleAnswer = p.answer || (p.id && p.dimensions ? p : null);
                const slug: string = p.shareSlug || (ans?.id ? ans.id.slice(0, 8) : '');
                setState((s) => ({
                  ...s,
                  status: ans ? 'done' : s.status,
                  answer: ans,
                  shareSlug: slug,
                  rateLimit: p.rateLimit ?? s.rateLimit,
                }));
                break;
              }
              case 'rate_limit': {
                const p = payload as RateLimitInfo;
                setState((s) => ({ ...s, rateLimit: p }));
                break;
              }
              case 'done': {
                setState((s) => ({ ...s, status: 'done' }));
                break;
              }
              case 'error': {
                const p = payload as { message: string };
                setState((s) => ({ ...s, status: 'error', error: p.message }));
                break;
              }
            }
          }
        }
      } catch {
        setState((s) => ({ ...s, status: 'error', error: 'Network error. Please try again.' }));
      }
    })();
  }, []);

  const retry = useCallback(() => {
    if (lastQ) ask(lastQ, lastT, lastIsNonAI);
  }, [ask, lastQ, lastT, lastIsNonAI]);

  return { ...state, ask, retry };
}
