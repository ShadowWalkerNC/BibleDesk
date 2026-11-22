'use client';

import { useState, useEffect } from 'react';
import Link from 'next/link';
import { Key, Sparkles, BookOpen, ExternalLink, Check, Trash2, X, ShieldCheck, UserCheck, LogIn, ChevronDown, ChevronUp, CheckCircle, AlertCircle, Loader2 } from 'lucide-react';
import { getAuthUser } from '@/lib/client-auth';
import styles from './ApiKeyModal.module.css';

interface ApiKeyModalProps {
  isOpen: boolean;
  onClose: () => void;
}

export default function ApiKeyModal({ isOpen, onClose }: ApiKeyModalProps) {
  const [apiKey, setApiKey] = useState('');
  const [museKey, setMuseKey] = useState('');
  const [saved, setSaved] = useState(false);
  const [hasExistingKey, setHasExistingKey] = useState(false);
  const [hasExistingMuseKey, setHasExistingMuseKey] = useState(false);
  const [user, setUser] = useState<any>(null);
  const [showOverride, setShowOverride] = useState(true);
  const [validating, setValidating] = useState(false);
  const [validationResult, setValidationResult] = useState<{
    valid: boolean;
    provider: string;
    message: string;
  } | null>(null);

  useEffect(() => {
    if (typeof window !== 'undefined' && isOpen) {
      const stored = localStorage.getItem('bibledesk_gemini_key') || '';
      const storedMuse = localStorage.getItem('bibledesk_muse_key') || '';
      setApiKey(stored);
      setMuseKey(storedMuse);
      setHasExistingKey(!!stored);
      setHasExistingMuseKey(!!storedMuse);
      setSaved(false);

      const sessionUser = getAuthUser();
      setUser(sessionUser);

      // Fetch server-synced keys if user is logged in
      if (sessionUser) {
        import('@/lib/client-auth').then(({ authHeaders }) => {
          fetch('/api/auth/me', { headers: authHeaders(), cache: 'no-store' })
            .then((r) => (r.ok ? r.json() : null))
            .then((data) => {
              if (data?.hasByokGemini) setHasExistingKey(true);
              if (data?.hasByokMuse) setHasExistingMuseKey(true);
            })
            .catch(() => {});
        });
      }
    }
  }, [isOpen]);

  if (!isOpen) return null;

  async function handleSave(e: React.FormEvent) {
    e.preventDefault();
    const trimmedGemini = apiKey.trim();
    const trimmedMuse = museKey.trim();

    if (trimmedGemini) {
      localStorage.setItem('bibledesk_gemini_key', trimmedGemini);
      setHasExistingKey(true);
    }
    if (trimmedMuse) {
      localStorage.setItem('bibledesk_muse_key', trimmedMuse);
      setHasExistingMuseKey(true);
    }

    // Sync to user account if logged in
    const sessionUser = getAuthUser();
    if (sessionUser) {
      const { authHeaders } = await import('@/lib/client-auth');
      await fetch('/api/auth/me', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json', ...authHeaders() },
        body: JSON.stringify({
          geminiKey: trimmedGemini || undefined,
          museKey: trimmedMuse || undefined,
        }),
      }).catch(() => {});
    }

    setSaved(true);
    setTimeout(() => {
      setSaved(false);
      onClose();
    }, 1000);
  }

  async function handleClear() {
    localStorage.removeItem('bibledesk_gemini_key');
    localStorage.removeItem('bibledesk_muse_key');
    setApiKey('');
    setMuseKey('');
    setHasExistingKey(false);
    setHasExistingMuseKey(false);
    setSaved(false);

    const sessionUser = getAuthUser();
    if (sessionUser) {
      const { authHeaders } = await import('@/lib/client-auth');
      await fetch('/api/auth/me', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json', ...authHeaders() },
        body: JSON.stringify({ geminiKey: null, museKey: null }),
      }).catch(() => {});
    }
  }

  async function handleValidate(provider: 'gemini' | 'muse') {
    const keyToValidate = provider === 'gemini' ? apiKey.trim() : museKey.trim();
    if (!keyToValidate) return;

    setValidating(true);
    setValidationResult(null);

    try {
      const res = await fetch('/api/byok/validate', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ apiKey: keyToValidate, provider }),
      });
      const data = await res.json();
      if (res.ok && data.valid) {
        setValidationResult({
          valid: true,
          provider,
          message: data.message || `Key verified successfully with ${provider === 'gemini' ? 'Google Gemini 3.5 Flash' : 'Muse AI'}.`,
        });
      } else {
        setValidationResult({
          valid: false,
          provider,
          message: data.error || 'Key validation failed. Please check your credentials.',
        });
      }
    } catch (err: unknown) {
      setValidationResult({
        valid: false,
        provider,
        message: err instanceof Error ? err.message : 'Network error validating key.',
      });
    } finally {
      setValidating(false);
    }
  }

  return (
    <div className={styles.overlay} onClick={onClose} role="dialog" aria-modal="true">
      <div className={styles.modal} onClick={(e) => e.stopPropagation()}>
        {/* Header */}
        <div className={styles.header}>
          <div className={styles.headerTitleRow}>
            <div className={styles.iconWrap} aria-hidden="true">
              <Sparkles size={18} />
            </div>
            <div>
              <h2 className={styles.title}>AI Study Assistant &amp; Keys</h2>
              <p className={styles.subtitle}>Google Gemini 5-Dimension Assistant Status</p>
            </div>
          </div>
          <button className={styles.closeBtn} onClick={onClose} aria-label="Close modal">
            <X size={18} />
          </button>
        </div>

        {/* Status for Signed In User */}
        {user ? (
          <div className={styles.includedBanner} style={{
            background: 'rgba(52, 211, 153, 0.1)',
            border: '1px solid rgba(52, 211, 153, 0.3)',
            borderRadius: 'var(--radius-sm)',
            padding: '1rem',
            marginBottom: '1.25rem'
          }}>
            <div style={{ display: 'flex', alignItems: 'center', gap: '8px', marginBottom: '4px' }}>
              <UserCheck size={18} style={{ color: '#34d399' }} />
              <strong style={{ color: '#34d399', fontSize: '0.9rem' }}>
                Gemini AI Included &amp; Active
              </strong>
            </div>
            <p style={{ margin: 0, fontSize: '0.8rem', color: 'var(--text-secondary)', lineHeight: 1.45 }}>
              You are signed in as <strong>{user.name || user.user_metadata?.name || user.email}</strong>.
              Your account includes automatic access to Google Gemini Flash for 5-dimension study questions (5 free AI answers/day, then BYOK for unlimited). No personal API key is required.
            </p>
          </div>
        ) : (
          <div className={styles.guestBanner} style={{
            background: 'rgba(212, 160, 23, 0.1)',
            border: '1px solid rgba(212, 160, 23, 0.3)',
            borderRadius: 'var(--radius-sm)',
            padding: '1rem',
            marginBottom: '1.25rem'
          }}>
            <div style={{ display: 'flex', alignItems: 'center', gap: '8px', marginBottom: '6px' }}>
              <Sparkles size={18} style={{ color: 'var(--gold-400)' }} />
              <strong style={{ color: 'var(--gold-400)', fontSize: '0.9rem' }}>
                Sign In to Unlock Free AI Assistant
              </strong>
            </div>
            <p style={{ margin: '0 0 10px 0', fontSize: '0.8rem', color: 'var(--text-secondary)', lineHeight: 1.45 }}>
              A verified account can use the server-hosted Gemini model when authentication is configured. You can also enter your own Gemini key to use the assistant as a guest.
            </p>
            <Link
              href="/login"
              onClick={onClose}
              style={{
                display: 'inline-flex',
                alignItems: 'center',
                gap: '6px',
                background: 'var(--gold-500)',
                color: 'var(--navy-950)',
                fontWeight: 600,
                fontSize: '0.85rem',
                padding: '0.45rem 0.9rem',
                borderRadius: 'var(--radius-xs)',
                textDecoration: 'none'
              }}
            >
              <LogIn size={14} />
              <span>Sign In or Create Account</span>
            </Link>
          </div>
        )}

        {/* Free Bible Guarantee Banner */}
        <div className={styles.infoBanner}>
          <div className={styles.infoBannerIcon}>
            <BookOpen size={18} />
          </div>
          <div className={styles.infoBannerText}>
            <strong>Bible Reader &amp; Concordance are 100% Free &amp; Open</strong>
            <p>
              All 6 translations (KJV, ASV, WEB, BBE, Darby, YLT), Strong’s Greek/Hebrew lexicons,
              and cross-references are bundled and work offline without any account or API key.
            </p>
          </div>
        </div>

        {/* Advanced BYOK Accordion for signed in users, or main form for guests */}
        {user && (
          <button
            type="button"
            onClick={() => setShowOverride(!showOverride)}
            style={{
              background: 'transparent',
              border: 'none',
              color: 'var(--text-muted)',
              fontSize: '0.8rem',
              display: 'flex',
              alignItems: 'center',
              gap: '6px',
              cursor: 'pointer',
              padding: '0.5rem 0',
              margin: '0.5rem 0',
            }}
          >
            <span>{showOverride ? 'Hide' : 'Show'} Custom API Key Override (for power users)</span>
            {showOverride ? <ChevronUp size={14} /> : <ChevronDown size={14} />}
          </button>
        )}

        {showOverride && (
          <form onSubmit={handleSave} className={styles.form}>
            <div className={styles.fieldGroup}>
              <label htmlFor="gemini-key-input" className={styles.label}>
                <Key size={14} className={styles.sparkleIcon} />
                <span>Custom Google Gemini API Key</span>
              </label>
              <input
                id="gemini-key-input"
                type="password"
                value={apiKey}
                onChange={(e) => {
                  setApiKey(e.target.value);
                  setSaved(false);
                }}
                placeholder="AIzaSy..."
                className={styles.input}
                autoComplete="off"
                spellCheck={false}
              />
              <p className={styles.fieldHint}>
                Overrides the default server quota with your own personal Gemini API key. Enables unlimited 5-dimension AI study answers.
              </p>
            </div>

            <div className={styles.fieldGroup}>
              <label htmlFor="muse-key-input" className={styles.label}>
                <Sparkles size={14} className={styles.sparkleIcon} />
                <span>Muse AI Account Token / Key</span>
              </label>
              <input
                id="muse-key-input"
                type="password"
                value={museKey}
                onChange={(e) => {
                  setMuseKey(e.target.value);
                  setSaved(false);
                }}
                placeholder="muse_..."
                className={styles.input}
                autoComplete="off"
                spellCheck={false}
              />
              <p className={styles.fieldHint}>
                Connects your personal Muse AI account so you can utilize your Muse account's quota instead of the default 5 free answers per day.
              </p>
            </div>

            {validationResult && (
              <div
                style={{
                  display: 'flex',
                  alignItems: 'flex-start',
                  gap: '8px',
                  padding: '0.65rem 0.85rem',
                  borderRadius: 'var(--radius-xs, 6px)',
                  fontSize: '0.82rem',
                  lineHeight: 1.4,
                  background: validationResult.valid ? 'rgba(52, 211, 153, 0.12)' : 'rgba(239, 68, 68, 0.1)',
                  border: `1px solid ${validationResult.valid ? 'rgba(52, 211, 153, 0.35)' : 'rgba(239, 68, 68, 0.3)'}`,
                  color: validationResult.valid ? '#047857' : '#b91c1c',
                  marginBottom: '1rem',
                }}
              >
                {validationResult.valid ? (
                  <CheckCircle size={16} style={{ flexShrink: 0, marginTop: '2px' }} />
                ) : (
                  <AlertCircle size={16} style={{ flexShrink: 0, marginTop: '2px' }} />
                )}
                <span>{validationResult.message}</span>
              </div>
            )}

            <div className={styles.linkRow}>
              <a
                href="https://aistudio.google.com/app/apikey"
                target="_blank"
                rel="noopener noreferrer"
                className={styles.externalLink}
              >
                <span>Get a free Gemini API key from Google AI Studio</span>
                <ExternalLink size={13} />
              </a>
            </div>

            <div className={styles.securityNote}>
              <ShieldCheck size={14} />
              <span>Private Key Storage: Your custom key is stored locally in your browser and synced only to your personal profile when signed in.</span>
            </div>

            {/* Action Buttons */}
            <div className={styles.actions}>
              {(hasExistingKey || hasExistingMuseKey) && (
                <button
                  type="button"
                  onClick={handleClear}
                  className={styles.clearBtn}
                  title="Remove custom API key"
                >
                  <Trash2 size={15} />
                  <span>Remove Key</span>
                </button>
              )}
              <div className={styles.rightActions}>
                <button
                  type="button"
                  onClick={() => handleValidate(apiKey.trim() ? 'gemini' : 'muse')}
                  disabled={validating || (!apiKey.trim() && !museKey.trim())}
                  className={styles.cancelBtn}
                  style={{
                    display: 'inline-flex',
                    alignItems: 'center',
                    gap: '5px',
                    borderColor: 'var(--gold-500, #b58414)',
                    color: 'var(--gold-700, #8f650b)',
                  }}
                >
                  {validating ? (
                    <>
                      <Loader2 size={13} className={styles.spinner} style={{ animation: 'spin 1s linear infinite' }} />
                      <span>Testing...</span>
                    </>
                  ) : (
                    <span>Test &amp; Validate</span>
                  )}
                </button>
                <button type="button" onClick={onClose} className={styles.cancelBtn}>
                  Cancel
                </button>
                <button
                  type="submit"
                  disabled={(!apiKey.trim() && !museKey.trim()) || saved}
                  className={`${styles.saveBtn} ${saved ? styles.saveBtnSuccess : ''}`}
                >
                  {saved ? (
                    <>
                      <Check size={16} />
                      <span>Saved!</span>
                    </>
                  ) : (
                    <span>Save Key</span>
                  )}
                </button>
              </div>
            </div>
          </form>
        )}
      </div>
    </div>
  );
}
