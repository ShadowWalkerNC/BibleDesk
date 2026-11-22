import { NextRequest, NextResponse } from 'next/server';
import { callGemini } from '@/lib/gemini';

export const runtime = 'nodejs';
export const dynamic = 'force-dynamic';

export async function POST(req: NextRequest) {
  try {
    const body = await req.json();
    const { apiKey, provider = 'gemini' } = body || {};

    if (!apiKey || typeof apiKey !== 'string' || apiKey.trim().length < 8) {
      return NextResponse.json(
        {
          success: false,
          valid: false,
          error: 'Please provide a valid API key string.',
        },
        { status: 400 }
      );
    }

    const trimmed = apiKey.trim();

    if (provider === 'gemini') {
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

        return NextResponse.json({
          success: true,
          valid: true,
          provider: 'gemini',
          model: 'gemini-3.5-flash',
          message: 'Key validated successfully with Google Gemini 3.5 Flash.',
        });
      } catch (err: unknown) {
        const errorMsg =
          err instanceof Error
            ? err.message
            : 'Could not authenticate with Google Gemini. Please check your key.';
        return NextResponse.json(
          {
            success: false,
            valid: false,
            error: errorMsg,
          },
          { status: 400 }
        );
      }
    }

    // Muse validation check
    if (provider === 'muse') {
      if (trimmed.startsWith('muse_') || trimmed.length >= 24) {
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
          error: 'Invalid Muse token format. Expected token starting with "muse_".',
        },
        { status: 400 }
      );
    }

    return NextResponse.json(
      { success: false, valid: false, error: 'Unsupported provider' },
      { status: 400 }
    );
  } catch (err: unknown) {
    const errorMsg = err instanceof Error ? err.message : 'Validation failed.';
    return NextResponse.json(
      { success: false, valid: false, error: errorMsg },
      { status: 500 }
    );
  }
}
