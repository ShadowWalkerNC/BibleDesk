'use client';

import { useRef, useState } from 'react';
import styles from './page.module.css';

import { prepareDraft, topics } from './draft';

export default function FeedbackForm({ webVersion, telemetry = false }: { webVersion: string; telemetry?: boolean }) {
  const [topic, setTopic] = useState(topics[0]);
  const [summary, setSummary] = useState('');
  const [details, setDetails] = useState('');
  const [share, setShare] = useState(false);
  const [layout, setLayout] = useState<'compact' | 'wide' | null>(null);
  const [reviewed, setReviewed] = useState(false);
  const [notice, setNotice] = useState('');
  const revision = useRef(0);

  function resetReview() {
    revision.current++;
    setReviewed(false);
    setNotice('');
  }
  function edit() {
    resetReview();
    setShare(false);
    setLayout(null);
  }

  const { body, draft, url } = prepareDraft(topic, summary, details, share,
    layout ? { version: webVersion, layout } : undefined);

  async function copy() {
    if (!reviewed || !body) return;
    const version = ++revision.current;
    try {
      await navigator.clipboard.writeText(draft);
      if (revision.current === version) setNotice('Draft copied. Nothing was sent.');
    } catch {
      if (revision.current === version) setNotice('Copy failed. Select the preview to copy it manually. Nothing was sent.');
    }
  }

  return (
    <div className={styles.page}>
      <a href="/">Back to BibleDesk</a>
      <h1>{telemetry ? 'Telemetry and feedback' : 'Feedback'}</h1>
      {telemetry && <>
        <h2>Windows desktop</h2>
        <p>Open F1 → Performance telemetry and privacy. Measurement is off by default. The session counts interface updates and those over 50 ms. Turn it off or exit to clear the counters. Including a snapshot in a draft is a separate choice. Nothing uploads automatically.</p>
        <h2>Website feedback</h2>
        <p><strong>Automatic telemetry is off.</strong> There is no background reporting switch. The optional setting below applies only to this draft. No tracking preference is stored.</p>
        <p>Enter a summary to enable the version and window size option. Check the preview, then uncheck the option to remove those details. Editing or clearing the draft also resets it. This cannot recall email you have already sent.</p>
      </>}
      <p><a href="/privacy">Privacy</a> · <a href="/terms">Terms and sources</a>{!telemetry && <> · <a href="/telemetry">Telemetry controls</a></>}</p>
      <p>Prepare a draft for BibleDesk support. Only you can send it from your email app.</p>
      <p>Leave out names, prayer requests, private notes and passwords. No files or support details are attached automatically. Sending email reveals your email address.</p>
      <fieldset>
        <legend>Topic</legend>
        {topics.map(value => (
          <label key={value}>
            <input type="radio" name="topic" value={value} checked={topic === value}
              onChange={() => { edit(); setTopic(value); }} /> {value}
          </label>
        ))}
      </fieldset>
      <label>Summary (required, up to 160 characters)
        <input type="text" required autoComplete="off" maxLength={160} value={summary}
          onChange={e => { edit(); setSummary(e.target.value); }} />
      </label>
      <label>Details or steps to reproduce (optional, up to 900 characters)
        <textarea rows={4} maxLength={900} autoComplete="off" value={details}
          onChange={e => { edit(); setDetails(e.target.value); }} />
      </label>
      <label className={styles.choice}>
        <input type="checkbox" checked={layout !== null} disabled={!body}
          onChange={e => {
            edit();
            setLayout(e.target.checked ? (window.matchMedia('(max-width: 760px)').matches ? 'compact' : 'wide') : null);
          }} />
        Include the website version and window size group (compact or wide) in this draft only. This option sends no automatic reports.
      </label>
      <label className={styles.choice}>
        <input type="checkbox" checked={share} disabled={!body}
          onChange={e => { resetReview(); setShare(e.target.checked); }} />
        Allow a reviewer to prepare a redacted issue for ShadowWalkerNC/BibleDesk on GitHub (optional). No issue is posted here.
      </label>
      <h2>Review your draft</h2>
      {body ? <>
        <pre>{draft}</pre>
        <label className={styles.choice}>
          <input type="checkbox" checked={reviewed}
            onChange={e => { resetReview(); setReviewed(e.target.checked); }} />
          I reviewed this draft and want to copy it or open my email app.
        </label>
      </> : <p>{summary.trim() ? 'Remove unsupported characters from the draft.' : 'Enter a summary to preview your draft.'}</p>}
      <div className={styles.actions}>
        {reviewed && body && (url.length <= 1800
          ? <a href={url} onClick={() => { revision.current++; setNotice('Email app requested. Check your draft there. Delivery is unconfirmed.'); }}>Open email draft</a>
          : <p>This draft is too long for an email link. Copy it instead.</p>)}
        <button type="button" disabled={!body || !reviewed} onClick={copy}>Copy draft</button>
        <button type="button" onClick={() => {
          edit(); setTopic(topics[0]); setSummary(''); setDetails(''); setNotice('Draft cleared.');
        }}>Clear draft</button>
      </div>
      <p role="status">{notice || 'Local draft only. Nothing has been submitted.'}</p>
    </div>
  );
}
