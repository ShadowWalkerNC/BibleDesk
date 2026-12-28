/**
 * /api/ask/stream — SSE streaming endpoint
 */

import { NextRequest } from 'next/server';
import { TRANSLATIONS, type TranslationId, type BibleAnswer } from '@/types';
import { MIN_QUESTION_LENGTH } from '@/lib/ask-validation';
import { runPipeline, type PipelineOptions } from '@/lib/pipeline';
import { runRAG } from '@/lib/rag';
import { saveAnswer } from '@/lib/answers';
import { getDb } from '@/db';
import { profiles } from '@/db/schema';
import { eq } from 'drizzle-orm';
import { checkAutoFlag, saveFlag } from '@/lib/moderation';
import { checkRateLimit, getClientIp, RateLimitNamespace } from '@/lib/rate-limit';
import { getAuthenticatedUser } from '@/lib/auth';
import { decryptByokKey } from '@/lib/byok-crypto';
import {
  formatGeminiErrorMessage,
  isUpstreamApiKeyError,
  isValidByokGeminiKey,
} from '@/lib/gemini';

export const runtime = 'nodejs';
export const dynamic = 'force-dynamic';
export const maxDuration = 300;

const VALID_TRANSLATIONS: TranslationId[] = TRANSLATIONS.map((t) => t.id);

function sse(event: string, data: unknown): string {
  return `event: ${event}\ndata: ${JSON.stringify(data)}\n\n`;
}

async function runAutoModeration(question: string, answer: BibleAnswer): Promise<void> {
  const result = await checkAutoFlag(question, answer);
  console.log(
    `[stream] Auto-flag check for answer ${answer.id}: ${result.flagged ? 'FLAGGED' : 'clear'} ` +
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
    console.log(`[stream] Auto-flag saved for answer ${answer.id} (flag ${flagId}): ${flagReason}`);
  } else {
    console.error(`[stream] saveFlag FAILED for flagged answer ${answer.id}: ${flagReason}`);
  }
}

export async function POST(req: NextRequest) {
  let question: string;
  let translation: TranslationId;

  try {
    const body = await req.json();
    question = (body.question ?? '').trim();
    translation = VALID_TRANSLATIONS.includes(body.translation)
      ? (body.translation as TranslationId)
      : 'web';
  } catch {
    return new Response(sse('error', { message: 'Invalid request body' }), {
      status: 400,
      headers: { 'Content-Type': 'text/event-stream' },
    });
  }

  if (!question || question.length < MIN_QUESTION_LENGTH) {
    return new Response(sse('error', { message: 'Question too short' }), {
      status: 400,
      headers: { 'Content-Type': 'text/event-stream' },
    });
  }

  const user = await getAuthenticatedUser(req);
  const rawUserGeminiKey = req.headers.get('x-gemini-api-key')?.trim() || undefined;
  const rawUserMuseKey = req.headers.get('x-muse-api-key')?.trim() || undefined;

  if (!user && !rawUserGeminiKey && !rawUserMuseKey) {
    return new Response(
      sse('error', {
        message: 'Please sign in or enter a free Gemini or Muse AI key to use the 5-Dimension AI Assistant.',
        code: 'AUTH_REQUIRED',
      }),
      { status: 401, headers: { 'Content-Type': 'text/event-stream' } }
    );
  }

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

  if (!user && rawUserGeminiKey && !isValidByokGeminiKey(rawUserGeminiKey)) {
    return new Response(
      sse('error', {
        message: 'Invalid Gemini API key format. Expected a key starting with "AIza".',
        code: 'INVALID_API_KEY',
      }),
      { status: 401, headers: { 'Content-Type': 'text/event-stream' } }
    );
  }

  if (
    !user &&
    !rawUserGeminiKey &&
    rawUserMuseKey &&
    !isValidByokGeminiKey(rawUserMuseKey)
  ) {
    return new Response(
      sse('error', {
        message: 'Invalid or unsupported BYOK API key for direct Gemini execution. Provide a valid Gemini API key starting with "AIza" or sign in.',
        code: 'INVALID_API_KEY',
      }),
      { status: 401, headers: { 'Content-Type': 'text/event-stream' } }
    );
  }

  const validGeminiByok =
    (candidateGeminiKey && isValidByokGeminiKey(candidateGeminiKey) ? candidateGeminiKey : undefined) ||
    (candidateMuseKey && isValidByokGeminiKey(candidateMuseKey) ? candidateMuseKey : undefined);

  const isUnlimited = Boolean(validGeminiByok);
  const dailyLimit = isUnlimited ? 10000 : 5;

  const rateLimitKey = user ? `user:${user.id}` : getClientIp(req);
  const rateLimit = await checkRateLimit(rateLimitKey, {
    namespace: RateLimitNamespace.ask,
    limit: dailyLimit,
  });

  if (!rateLimit.allowed) {
    return new Response(
      sse('error', {
        message: `You've reached your free daily limit of 5 AI answers. Add your own free Gemini API key in settings for unlimited answers! Resets at ${rateLimit.resetAt.toLocaleTimeString()}.`,
        code: 'RATE_LIMITED',
        rateLimit: { remaining: 0, limit: dailyLimit, resetAt: rateLimit.resetAt.toISOString() },
      }),
      { status: 429, headers: { 'Content-Type': 'text/event-stream' } }
    );
  }

  const encoder = new TextEncoder();

  const stream = new ReadableStream({
    async start(controller) {
      function emit(event: string, data: unknown) {
        controller.enqueue(encoder.encode(sse(event, data)));
      }
      try {
        const ragResult = await runRAG(question).catch(() => null);
        if (ragResult?.exactMatch && ragResult.exactAnswer) {
          const exactAns = ragResult.exactAnswer;
          const shareSlug = exactAns.id.slice(0, 8);
          emit('rate_limit', {
            remaining: rateLimit.remaining,
            limit: dailyLimit,
          });
          emit('answer', {
            answer: exactAns,
            ...exactAns,
            shareSlug,
            rateLimit: {
              remaining: rateLimit.remaining,
              limit: dailyLimit,
            },
          });
          emit('done', {});
          return;
        }
        const ragContext = ragResult?.contextPrompt || '';

        const options: PipelineOptions & {
          onStageComplete?: (stage: number, name: string, duration_ms: number) => void;
        } = {
          translation,
          ragContext,
          // Never fall back to server keys when in BYOK mode (validGeminiByok is set).
          apiKey: validGeminiByok,
          onStageComplete(stage, name, duration_ms) {
            emit('stage', { stage, name, duration_ms });
          },
        };

        const { answer } = await runPipeline(question, options);

        saveAnswer(answer)
          .then(() => runAutoModeration(question, answer))
          .catch((e: unknown) =>
            console.error('[stream] saveAnswer failed:', e)
          );

        const shareSlug = answer.id.slice(0, 8);
        emit('rate_limit', {
          remaining: rateLimit.remaining,
          limit: dailyLimit,
        });
        emit('answer', {
          answer,
          ...answer,
          shareSlug,
          rateLimit: {
            remaining: rateLimit.remaining,
            limit: dailyLimit,
          },
        });
        emit('done', {});
      } catch (err: unknown) {
        if (isUpstreamApiKeyError(err)) {
          emit('error', {
            message: formatGeminiErrorMessage(err),
            code: 'INVALID_API_KEY',
          });
        } else {
          console.error('[stream] Unhandled error:', err);
          emit('error', {
            message: 'An unexpected error occurred while generating your answer.',
            code: 'AI_ERROR',
          });
        }
      } finally {
        controller.close();
      }
    },
  });

  return new Response(stream, {
    headers: {
      'Content-Type': 'text/event-stream',
      'Cache-Control': 'no-cache, no-transform',
      Connection: 'keep-alive',
      'X-Accel-Buffering': 'no',
    },
  });
}
