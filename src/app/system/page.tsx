'use client';

import { useState } from 'react';
import { authHeaders, getAuthToken } from '@/lib/client-auth';
import styles from '../feedback/page.module.css';

export default function SystemPage() {
  const [notice, setNotice] = useState('');
  async function exportStudyData(withAccount: boolean) {
    try {
      // Collect local-first storage items using the canonical keys from /bible and /prayer
      const localNotesMap: Record<string, string> = Object.create(null);
      try {
        const legacyNotes = JSON.parse(localStorage.getItem('bibledesk_verse_notes') || '{}');
        if (legacyNotes && typeof legacyNotes === 'object') {
          Object.assign(localNotesMap, legacyNotes);
        }
      } catch { throw new Error("Unreadable legacy notes"); }
      for (let i = 0; i < localStorage.length; i++) {
        const k = localStorage.key(i);
        if (k && k.startsWith('biblenote:')) {
          const val = localStorage.getItem(k);
          if (val) localNotesMap[k.slice('biblenote:'.length)] = val;
        }
      }

      const localPrayers = localStorage.getItem('bibledesk_prayer_care_store') || '{}';
      const localHighlights =
        localStorage.getItem('bibledesk_verse_highlights') ||
        localStorage.getItem('bibledesk_highlights') ||
        '{}';
      const localPlanProgress =
        localStorage.getItem('bibledesk_reading_plans') ||
        localStorage.getItem('bibledesk_plan_progress') ||
        '{}';

      const token = withAccount ? getAuthToken() : null;
      if (withAccount && !token) throw new Error('Sign-in required');
      const headers = token ? authHeaders() : {};
      async function accountRows(field: 'notes' | 'collections') {
        if (!token) return [];
        const res = await fetch('/api/' + field, { headers, cache: 'no-store' });
        if (!res.ok) throw new Error('Account export unavailable');
        const data = await res.json();
        if (!data.success || data.localOnly || !Array.isArray(data[field])) throw new Error('Incomplete export');
        return data[field];
      }
      const [serverNotes, serverCollections] = await Promise.all([accountRows('notes'), accountRows('collections')]);
      if (withAccount && token !== getAuthToken()) throw new Error('Session changed');

      const backupPackage = {
        meta: {
          app: 'BibleDesk',
          version: '1.0.0',
          exportedAt: new Date().toISOString(),
          type: 'study_export',
          includesAccount: withAccount,
        },
        localNotes: localNotesMap,
        localPrayers: JSON.parse(localPrayers),
        localHighlights: JSON.parse(localHighlights),
        localPlanProgress: JSON.parse(localPlanProgress),
        serverNotes,
        serverCollections,
      };

      const blob = new Blob([JSON.stringify(backupPackage, null, 2)], { type: 'application/json' });
      const url = URL.createObjectURL(blob);
      const a = document.createElement('a');
      a.href = url;
      a.download = `bibledesk-study-export-${new Date().toISOString().slice(0, 10)}.json`;
      a.click();
      URL.revokeObjectURL(url);

      setNotice('Export requested. Check the downloaded file before relying on it.');
    } catch {
      setNotice('Export unavailable. Check browser storage and your session. Existing data was not changed.');
    }
  }

  return (
    <article className={styles.page}>
      <h1>Service status and study export</h1>
      <p><a href="/api/health">Check web service availability</a>. This shows the website version and response status. It does not verify sync or backups. Your Windows library stays separate.</p>
      <h2>Export study data</h2>
      <p>Only use this on your own browser profile. This unencrypted JSON can include older local notes, highlights, reading plans and prayers from this browser. Choose the account option only to include signed-in notes and collections. It is not a complete backup of every library.</p>
      <p>Keep the file private. This page cannot restore or overwrite records. Keep any earlier backup files.</p>
      <div className={styles.actions}>
        <button type="button" onClick={() => exportStudyData(false)}>Export browser data only</button>
        <button type="button" onClick={() => exportStudyData(true)}>Include signed-in account data</button>
      </div>
      <p role="status">{notice}</p>
      <a href="/privacy">Privacy</a> · <a href="/bible">Return to Scripture</a>
    </article>
  );
}
