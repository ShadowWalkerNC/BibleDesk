import { NextRequest, NextResponse } from 'next/server';
import {
  callGemini,
  formatGeminiErrorMessage,
  GEMINI_MODELS,
  isValidByokGeminiKey,
  isValidByokMuseKey,
} from '@/lib/gemini';
import { checkRateLimit, getClientIp, RateLimitNamespace } from '@/lib/rate-limit';

export const runtime = 'nodejs';
export const dynamic = 'force-dynamic';

export async function POST(req: NextRequest) {
  try {
    const rateLimit = await checkRateLimit(getClientIp(req), {
      namespace: RateLimitNamespace.byokValidate,
      limit: 20,
      windowMs: 60 * 60 * 1000,
    });

    if (!rateLimit.allowed) {
      return NextResponse.json(
        {
          success: false,
          valid: false,
          error: 'Too many key validation attempts. Please try again later.',
        },
        {
          status: 429,
          headers: {
            'X-RateLimit-Remaining': '0',
            'X-RateLimit-Reset': rateLimit.resetAt.toISOString(),
          },
        }
      );
    }

    const body = await req.json().catch(() => null);
    const rawKey = body?.apiKey ?? body?.key;
    const provider = typeof body?.provider === 'string' ? body.provider.trim().toLowerCase() : 'gemini';

    if (!rawKey || typeof rawKey !== 'string' || rawKey.trim().length < 8) {
      return NextResponse.json(
        {
          success: false,
          valid: false,
          error: 'Please provide a valid API key string in { "apiKey": "..." } (or "key").',
        },
        { status: 400 }
      );
    }

    const trimmed = rawKey.trim();

    if (provider === 'gemini') {
      if (!isValidByokGeminiKey(trimmed)) {
        return NextResponse.json(
          {
            success: false,
            valid: false,
            error: 'Invalid Gemini API key format. Expected a key starting with "AIza".',
          },
          { status: 400 }
        );
      }

      try {
        await callGemini(
          'Respond with JSON {"status":"ok"}',
          'ping',
          trimmed,
          {
            maxOutputTokens: 16,
            thinkingBudget: 0,
            responseMimeType: 'application/json',
          }
        );

        const primaryModel = GEMINI_MODELS[0] || 'gemini-2.5-flash';
        return NextResponse.json({
          success: true,
          valid: true,
          provider: 'gemini',
          model: primaryModel,
          message: `Key validated successfully with Google Gemini (${primaryModel}).`,
        });
      } catch (err: unknown) {
        return NextResponse.json(
          {
            success: false,
            valid: false,
            error: formatGeminiErrorMessage(err),
          },
          { status: 400 }
        );
      }
    }

    // Muse validation check
    if (provider === 'muse') {
      if (isValidByokMuseKey(trimmed)) {
        return NextResponse.json({
          success: true,
          valid: true,
          provider: 'muse',
          message: 'Muse AI token format verified.',
        });
      }
      return NextResponse.json(
        {
          success: false,
          valid: false,
          error: 'Invalid Muse token format. Expected a token starting with "muse_".',
        },
        { status: 400 }
      );
    }

    return NextResponse.json(
      { success: false, valid: false, error: 'Unsupported provider.' },
      { status: 400 }
    );
  } catch (err: unknown) {
    console.error('[api/byok/validate] Error:', err);
    return NextResponse.json(
      { success: false, valid: false, error: 'Validation failed. Please try again.' },
      { status: 500 }
    );
  }
}
