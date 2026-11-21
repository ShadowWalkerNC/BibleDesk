/**
 * gemini.ts — Google Gemini client entry point (SERVER ONLY)
 *
 * This matches the interface expected by the route handlers and pipeline,
 * dynamically wrapping model calls using Google's GenAI SDK with a resilient
 * Flash model fallback chain.
 */

import { GoogleGenAI } from '@google/genai';

const GEMINI_MODELS = Array.from(
  new Set(
    [
      process.env.GEMINI_MODEL?.trim(),
      'gemini-3.5-flash',
      'gemini-3.5-flash-lite',
      'gemini-3.8-flash',
      'gemini-flash-latest',
    ].filter((m): m is string => Boolean(m))
  )
);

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
