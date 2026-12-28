'use client';

import { useState } from 'react';
import styles from './page.module.css';

const recipient = 'shadowwalkernc@muse.ai';
const subject = 'BibleDesk feedback';

export default function FeedbackPage() {
  const [topic, setTopic] = useState('Problem');
  const [description, setDescription] = useState('');
  const [steps, setSteps] = useState('');
  const [notice, setNotice] = useState('');
  const body = description.trim()
    ? ['BibleDesk Web\n' + topic, description.trim(), steps.trim() && 'Steps to reproduce\n' + steps.trim()].filter(Boolean).join('\n\n')
    : '';
  const draft = `To: ${recipient}\nSubject: ${subject}\n\n${body}`;
  const url = `mailto:${recipient}?subject=${encodeURIComponent(subject)}&body=${encodeURIComponent(body.replace(/\n/g, '\r\n'))}`;

  async function copy() {
    try {
      await navigator.clipboard.writeText(draft);
      setNotice('Draft copied. Nothing was sent.');
    } catch {
      setNotice('Select the draft above and copy it into your email app.');
    }
  }

  return (
    <main className={styles.page}>
      <a href="/bible">Back to BibleDesk</a>
      <h1>Feedback</h1>
      <p>Review your draft here. Only you can send it from your email app.</p>
      <p>Leave out passwords, private notes and identifying details. Nothing is attached.</p>
      <fieldset onChange={() => setNotice('')}>
        <legend>Topic</legend>
        {['Problem', 'Suggestion', 'Question'].map(value => (
          <label key={value}>
            <input type="radio" name="topic" value={value} checked={topic === value} onChange={() => setTopic(value)} /> {value}
          </label>
        ))}
      </fieldset>
      <label>Description (required, up to 600 characters)
        <textarea required rows={4} maxLength={600} value={description} placeholder="What happened? What did you expect?"
          onChange={e => { setNotice(''); setDescription(e.target.value); }} />
      </label>
      <label>Steps to reproduce (optional, up to 300 characters)
        <textarea rows={2} maxLength={300} value={steps}
          onChange={e => { setNotice(''); setSteps(e.target.value); }} />
      </label>
      <h2>Review your email</h2>
      <pre>{draft}</pre>
      {!body ? <p>Enter a description to prepare your email.</p> : (
        <div className={styles.actions}>
          {url.length <= 1800
            ? <a href={url}>Open email draft</a>
            : <p>This draft is too long for an email link. Copy it into your email app.</p>}
          <button type="button" onClick={copy}>Copy draft</button>
          <button type="button" onClick={() => {
            setTopic('Problem'); setDescription(''); setSteps(''); setNotice('Draft cleared.');
          }}>Clear draft</button>
        </div>
      )}
      <p role="status">{notice}</p>
    </main>
  );
}
