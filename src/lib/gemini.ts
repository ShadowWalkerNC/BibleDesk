/**
 * gemini.ts — Google Gemini client entry point (SERVER ONLY)
 *
 * This matches the interface expected by the route handlers and pipeline,
 * dynamically wrapping model calls using Google's GenAI SDK with a resilient
 * GA Flash model fallback chain.
 */

import { GoogleGenAI } from '@google/genai';

export const GEMINI_MODELS = Array.from(
  new Set(
    [
      process.env.GEMINI_MODEL?.trim(),
      'gemini-2.5-flash',
      'gemini-2.0-flash',
      'gemini-flash-latest',
    ].filter((m): m is string => Boolean(m))
  )
);

/**
 * Validates that a user-supplied BYOK Gemini API key matches Google AI Studio format.
 * Prevents arbitrary strings from unlocking unlimited BYOK quota or draining server keys.
 */
export function isValidByokGeminiKey(key: string | null | undefined): boolean {
  const trimmed = key?.trim();
  if (!trimmed) return false;
  return /^AIza[A-Za-z0-9_-]{21,}$/.test(trimmed);
}

/**
 * Validates a user-supplied Muse API key format (or Gemini-formatted key forwarded via Muse).
 */
export function isValidByokMuseKey(key: string | null | undefined): boolean {
  const trimmed = key?.trim();
  if (!trimmed) return false;
  return /^muse_[A-Za-z0-9_-]{16,}$/.test(trimmed) || isValidByokGeminiKey(trimmed);
}

/**
 * Returns true when an upstream AI error indicates an invalid, revoked, or unauthorized API key.
 */
export function isUpstreamApiKeyError(err: unknown): boolean {
  const status = (err as { status?: number })?.status;
  const msg = err instanceof Error ? err.message : String(err ?? '');
  return (
    status === 401 ||
    status === 403 ||
    /API_KEY_INVALID|API key not valid|INVALID_ARGUMENT.*API key|UNAUTHENTICATED|PERMISSION_DENIED.*key|invalid x-api-key|authentication_error/i.test(
      msg
    )
  );
}

/**
 * Maps raw upstream Gemini/Google errors to clean, user-facing messages
 * without leaking raw JSON error blobs or internal stack traces.
 */
export function formatGeminiErrorMessage(err: unknown): string {
  if (isUpstreamApiKeyError(err)) {
    return 'Invalid Gemini API key. Check that the key is active in Google AI Studio.';
  }
  const status = (err as { status?: number })?.status;
  const msg = err instanceof Error ? err.message : String(err ?? '');
  if (status === 429 || /RESOURCE_EXHAUSTED|quota/i.test(msg)) {
    return 'Gemini API quota exceeded for this key. Wait a moment or check your Google AI Studio quota.';
  }
  if (status === 400 || /INVALID_ARGUMENT/i.test(msg)) {
    return 'Gemini rejected the request or API key format. Verify your key in Google AI Studio.';
  }
  return 'Could not authenticate with Google Gemini. Please check your key and try again.';
}

let _serverAi: GoogleGenAI | null = null;

function getServerGeminiClient(): GoogleGenAI | null {
  if (!_serverAi && process.env.GEMINI_API_KEY) {
    _serverAi = new GoogleGenAI({ apiKey: process.env.GEMINI_API_KEY });
  }
  return _serverAi;
}

function isRetryableModelError(err: unknown): boolean {
  const msg = err instanceof Error ? err.message : String(err);
  const status = (err as { status?: number })?.status;
  if (
    status === 401 ||
    status === 403 ||
    status === 429 ||
    /API_KEY_INVALID|API key not valid|PERMISSION_DENIED|RESOURCE_EXHAUSTED/i.test(msg)
  ) {
    return false;
  }
  return (
    status === 404 ||
    status === 503 ||
    /404|NOT_FOUND|503|UNAVAILABLE|timeout|timed out|overloaded|ECONNRESET|ETIMEDOUT|fetch failed/i.test(msg)
  );
}

export interface GeminiCallOptions {
  maxOutputTokens?: number;
  temperature?: number;
  responseMimeType?: string;
  thinkingBudget?: number;
}

/**
 * Common call helper to complete a text prompt using Google Gemini Flash.
 * Supports Bring-Your-Own-Key (BYOK) passed from client requests,
 * falling back to server environment variable if configured.
 */
export async function callGemini(
  systemInstruction: string,
  prompt: string,
  apiKeyOverride?: string,
  options?: GeminiCallOptions
): Promise<string> {
  let ai: GoogleGenAI | null = null;

  if (apiKeyOverride && apiKeyOverride.trim().length > 0) {
    ai = new GoogleGenAI({ apiKey: apiKeyOverride.trim() });
  } else {
    ai = getServerGeminiClient();
  }

  if (!ai) {
    throw new Error(
      'Gemini API key is required for AI features. Please enter your free Gemini API key in Settings (Bible text & study reader remain 100% free and shared).'
    );
  }

  let lastError: unknown;

  for (const model of GEMINI_MODELS) {
    try {
      const response = await ai.models.generateContent({
        model,
        contents: prompt,
        config: {
          systemInstruction,
          maxOutputTokens: Math.max(options?.maxOutputTokens ?? 2048, 4096),
          temperature: options?.temperature ?? 0.3,
          responseMimeType: options?.responseMimeType ?? 'application/json',
          thinkingConfig: {
            thinkingBudget: options?.thinkingBudget ?? 0,
          },
        },
      });

      return response.text || '';
    } catch (err) {
      lastError = err;
      if (!isRetryableModelError(err)) {
        throw err;
      }
      const message = err instanceof Error ? err.message : String(err);
      console.warn(`[gemini] Model ${model} unavailable (${message.slice(0, 120)}), trying next model...`);
    }
  }

  throw lastError instanceof Error
    ? lastError
    : new Error('All configured Gemini models failed to respond.');
}
