// Local preview and email draft share the same explicitly selected fields.
export const recipient = 'shadowwalkernc@muse.ai';
export const subject = 'BibleDesk feedback';
export const topics = ['Issue', 'Idea', 'Praise', 'Question'];
const invalid = /[\u0000-\u0009\u000b-\u001f\u007f-\u009f\u2028-\u202e\u2066-\u2069\ud800-\udfff]/u;

export function prepareDraft(topic: string, summary: string, details: string, share: boolean,
  context?: { version: string; layout: 'compact' | 'wide' }) {
  const valid = topics.includes(topic) && summary.trim() && !summary.includes('\n')
    && summary.length <= 160 && details.length <= 900 && !invalid.test(summary + details);
  const support = context && /^\d+\.\d+\.\d+$/.test(context.version)
    && (context.layout === 'compact' || context.layout === 'wide')
    ? [`Website version: ${context.version}`, `Window group: ${context.layout}`] : [];
  const body = valid ? [
    'BibleDesk feedback v1', 'Source: Web', 'Topic: ' + topic,
    'Redacted public issue: ' + (share === true ? 'Yes' : 'No'), 'Summary: ' + summary.trim(),
    ...support,
    ...(details.trim() ? ['', details.trim()] : []),
  ].join('\n') : '';
  const draft = 'To: ' + recipient + '\nSubject: ' + subject + '\n\n' + body;
  const url = 'mailto:' + recipient + '?subject=' + encodeURIComponent(subject)
    + '&body=' + encodeURIComponent(body.replace(/\n/g, '\r\n'));
  return { body, draft, url };
}
