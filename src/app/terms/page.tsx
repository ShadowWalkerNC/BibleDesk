import release from '../../../docs/windows-1.0.1.json';
import styles from '../feedback/page.module.css';

export default function TermsPage() {
  return (
    <article className={styles.page}>
      <h1>Terms and sources</h1>
      <p>BibleDesk is free for personal study. This page describes source notices and current limits. It does not ask you to accept a new agreement.</p>
      <h2>Windows {release.version} · U.S. edition</h2>
      <p>Setup includes the unchanged 66-book World English Bible Classic selection. The other four editions are optional. See each publisher’s notice before reusing a text.</p>
      <ul>{release.editions.map(e => <li key={e.id}><a href={e.rights}>{e.title}</a></li>)}</ul>
      <p>Keep the World English Bible name for unchanged text only. The U.S. release is publicly accessible. Availability does not establish rights in every territory or cover other editions, voices, images or annotations.</p>
      <p>The web reader has a different catalog, including Bible in Basic English. A web selection is not permission to redistribute a pack. KJV is excluded from this Windows release.</p>
      <h2>Software and community</h2>
      <p><a href={release.nativeSource + '/notices'}>Windows source and license notices</a> · <a href={release.notes}>Release notes</a> · <a href="/privacy">Privacy</a></p>
      <p>Back up your library before upgrading. The installer and application are unsigned. Windows notices are installed under notices/{release.version}. Follow the <a href="/download">checksum instructions</a>. Keep private details out of public issue reports.</p>
    </article>
  );
}
