// BibleDesk — Main Ask API Route
// POST /api/ask
//
// SECURITY: Server Route — Anthropic + OpenAI + server Gemini keys never reach the browser.

import { NextRequest, NextResponse } from 'next/server';
import { generateBibleAnswer } from '@/lib/claude';
import { saveAnswer } from '@/lib/answers';
import { getDb } from '@/db';
import { profiles } from '@/db/schema';
import { eq } from 'drizzle-orm';
import { checkAutoFlag, saveFlag } from '@/lib/moderation';
import { checkRateLimit, getClientIp, RateLimitNamespace } from '@/lib/rate-limit';
import { runRAG } from '@/lib/rag';
import { getAuthenticatedUser } from '@/lib/auth';
import { decryptByokKey } from '@/lib/byok-crypto';
import {
  formatGeminiErrorMessage,
  isUpstreamApiKeyError,
  isValidByokGeminiKey,
} from '@/lib/gemini';
import type { AskRequest, ApiResponse, BibleAnswer } from '@/types';
import { MIN_QUESTION_LENGTH } from '@/lib/ask-validation';

const MAX_QUESTION_LENGTH = 500;

function sanitizeQuestion(q: string): string {
  return q.trim().replace(/\s+/g, ' ').slice(0, MAX_QUESTION_LENGTH);
}

async function runAutoModeration(question: string, answer: BibleAnswer): Promise<void> {
  const result = await checkAutoFlag(question, answer);
  console.log(
    `[ask] Auto-flag check for answer ${answer.id}: ${result.flagged ? 'FLAGGED' : 'clear'} ` +
    `(pipeline self-grade status: ${answer.status})`
  );
  if (!result.flagged) return;

  const flagReason = [
    `categories: ${result.categories.join(', ') || 'none'}`,
    `keywords: ${result.reasons.join(', ') || 'none'}`,
  ].join('; ');

  const flagId = await saveFlag({
    answerId: answer.id,
    question,
    flagType: 'auto',
    flagReason,
  });

  if (flagId) {
    console.log(`[ask] Auto-flag saved for answer ${answer.id} (flag ${flagId}): ${flagReason}`);
  } else {
    console.error(`[ask] saveFlag FAILED for flagged answer ${answer.id}: ${flagReason}`);
  }
}

export async function POST(req: NextRequest): Promise<NextResponse<ApiResponse>> {
  let usingByokKey = false;
  try {
    // ── 1. Parse + validate ──────────────────────────────────────────────────
    let body: AskRequest;
    try {
      body = await req.json();
    } catch {
      return NextResponse.json(
        { success: false, error: 'Invalid request body', code: 'INVALID_INPUT' },
        { status: 400 }
      );
    }

    const question = sanitizeQuestion(body.question ?? '');
    const translation = body.translation ?? 'web';

    if (question.length < MIN_QUESTION_LENGTH) {
      return NextResponse.json(
        { success: false, error: 'Question is too short. Please ask a complete question.', code: 'INVALID_INPUT' },
        { status: 400 }
      );
    }

    // ── 2. Authenticate User & Validate AI Access ────────────────────────────
    const user = await getAuthenticatedUser(req);
    // BYOK keys travel by header ONLY (x-gemini-api-key / x-muse-api-key) — never the request body.
    const rawUserGeminiKey = req.headers.get('x-gemini-api-key')?.trim() || undefined;
    const rawUserMuseKey = req.headers.get('x-muse-api-key')?.trim() || undefined;

    if (!user && !rawUserGeminiKey && !rawUserMuseKey) {
      return NextResponse.json(
        {
          success: false,
          error: 'Please sign in or enter a free Gemini or Muse AI key to use the 5-Dimension AI Assistant.',
          code: 'AUTH_REQUIRED',
        },
        { status: 401 }
      );
    }

    // Resolve user subscription profile & stored BYOK keys
    let storedGeminiKey: string | null = null;
    let storedMuseKey: string | null = null;
    if (user) {
      try {
        const db = await getDb();
        const rows = await db
          .select({
            byokGeminiKey: profiles.byokGeminiKey,
            byokMuseKey: profiles.byokMuseKey,
          })
          .from(profiles)
          .where(eq(profiles.id, user.id))
          .limit(1);
        storedGeminiKey = decryptByokKey(rows[0]?.byokGeminiKey);
        storedMuseKey = decryptByokKey(rows[0]?.byokMuseKey);
      } catch {
        // Fall back gracefully
      }
    }

    const candidateGeminiKey = rawUserGeminiKey || storedGeminiKey || undefined;
    const candidateMuseKey = rawUserMuseKey || storedMuseKey || undefined;

    // Reject obviously invalid guest-supplied BYOK headers with 401 instead of
    // unlocking quota or draining server keys.
    if (!user && rawUserGeminiKey && !isValidByokGeminiKey(rawUserGeminiKey)) {
      return NextResponse.json(
        {
          success: false,
          error: 'Invalid Gemini API key format. Expected a key starting with "AIza".',
          code: 'INVALID_API_KEY',
        },
        { status: 401 }
      );
    }

    if (
      !user &&
      !rawUserGeminiKey &&
      rawUserMuseKey &&
      !isValidByokGeminiKey(rawUserMuseKey)
    ) {
      return NextResponse.json(
        {
          success: false,
          error: 'Invalid or unsupported BYOK API key for direct Gemini execution. Provide a valid Gemini API key starting with "AIza" or sign in.',
          code: 'INVALID_API_KEY',
        },
        { status: 401 }
      );
    }

    // Unlimited BYOK quota applies ONLY when the caller supplies a syntactically
    // valid provider key that executes directly (no server key fallback).
    const validGeminiByok =
      (candidateGeminiKey && isValidByokGeminiKey(candidateGeminiKey) ? candidateGeminiKey : undefined) ||
      (candidateMuseKey && isValidByokGeminiKey(candidateMuseKey) ? candidateMuseKey : undefined);

    const isUnlimited = Boolean(validGeminiByok);
    usingByokKey = isUnlimited;
    const dailyLimit = isUnlimited ? 10000 : 5;

    // Rate limit check: keyed by user ID if authenticated, else IP
    const rateLimitKey = user ? `user:${user.id}` : getClientIp(req);
    const rateLimit = await checkRateLimit(rateLimitKey, {
      namespace: RateLimitNamespace.ask,
      limit: dailyLimit,
    });

    if (!rateLimit.allowed) {
      return NextResponse.json(
        {
          success: false,
          error: `You've reached your free daily limit of 5 AI answers. Add your own free Gemini API key in settings for unlimited answers! Resets at ${rateLimit.resetAt.toLocaleTimeString()}.`,
          code: 'RATE_LIMITED',
        },
        {
          status: 429,
          headers: {
            'X-RateLimit-Limit': String(dailyLimit),
            'X-RateLimit-Remaining': '0',
            'X-RateLimit-Reset': rateLimit.resetAt.toISOString(),
          },
        }
      );
    }

    // ── 3. RAG lookup ────────────────────────────────────────────────────────
    const rag = await runRAG(question);

    if (rag.exactMatch && rag.exactAnswer) {
      return NextResponse.json(
        { success: true, answer: rag.exactAnswer },
        {
          headers: {
            'X-RateLimit-Remaining': String(rateLimit.remaining),
            'X-RAG-Hit': 'exact',
          },
        }
      );
    }

    // ── 4. Run pipeline ──────────────────────────────────────────────────────
    const ragHitType = rag.contextMatches.length > 0 ? 'context' : 'none';

    const answer = await generateBibleAnswer(question, {
      translation,
      ragContext: rag.contextPrompt,
      // Never fall back to server keys when in BYOK mode (validGeminiByok is set).
      apiKey: validGeminiByok,
    });

    // ── 5. Persist + capture share slug (non-blocking) ───────────────────────
    const shareSlug = answer.id.slice(0, 8);

    saveAnswer(answer)
      .then(() => runAutoModeration(question, answer))
      .catch((err) =>
        console.error('[ask] Failed to save answer:', err)
      );

    return NextResponse.json(
      { success: true, answer, shareSlug },
      {
        headers: {
          'X-RateLimit-Remaining': String(rateLimit.remaining),
          'X-RAG-Hit': ragHitType,
        },
      }
    );
  } catch (err) {
    if (usingByokKey && isUpstreamApiKeyError(err)) {
      return NextResponse.json(
        {
          success: false,
          error: formatGeminiErrorMessage(err),
          code: 'INVALID_API_KEY',
        },
        { status: 401 }
      );
    }
    if (isUpstreamApiKeyError(err)) {
      console.error('[ask] Upstream API key error:', err instanceof Error ? err.message : err);
      return NextResponse.json(
        {
          success: false,
          error: 'AI provider authentication failed. Please check your API key configuration.',
          code: 'INVALID_API_KEY',
        },
        { status: 401 }
      );
    }
    console.error('[ask] Unhandled error:', err);
    return NextResponse.json(
      {
        success: false,
        error: 'Something went wrong generating your answer. Please try again.',
        code: 'AI_ERROR',
      },
      { status: 500 }
    );
  }
}
