import WINDOWS_SOURCE from '../../../docs/windows-1.0.1.json';
import Link from 'next/link';
import styles from './page.module.css';

export default function DevelopersPage() {
  return (
    <div className={styles.container}>
      <header className={styles.header}>
        <h1 className={styles.title}>BibleDesk developer platform</h1>
        <p className={styles.subtitle}>
          BibleDesk is moving toward one reusable Rust Scripture core and versioned Rust server contract.
          The current Next.js web backend is transitional. New integrations should wait for the verified contract.
        </p>
        <p><Link href="/privacy">Privacy</Link> · <Link href="/terms">Terms and sources</Link> · <Link href="/telemetry">Telemetry</Link></p>
      </header>
      <section className={styles.section}>
        <h2 className={styles.sectionTitle}>Contribute to the project</h2>
        <p>Review the existing source, edition provenance and release notes. Help verify accessibility, offline reading, data rights and rebuildable packages. Do not add unlicensed Scripture or share private study data.</p>
        <div className={styles.cardGrid}>
          <div className={styles.guideCard}><div><h3 className={styles.guideTitle}>Project source</h3><p className={styles.guideText}>Review the repository and contribution guidelines before proposing a change.</p></div><a href="https://github.com/ShadowWalkerNC/BibleDesk" className={styles.linkBtn}>GitHub repository</a></div>
          <div className={styles.guideCard}><div><h3 className={styles.guideTitle}>Windows {WINDOWS_SOURCE.version} source</h3><p className={styles.guideText}>Inspect the exact Rust reader, manual update check, local performance counters and installer recipe.</p></div><a href={WINDOWS_SOURCE.nativeSource} className={styles.linkBtn}>Browse native source</a></div>
          <div className={styles.guideCard}><div><h3 className={styles.guideTitle}>Release notes</h3><p className={styles.guideText}>Match the tag and filename to the download page. The web service version is separate from the Windows version.</p></div><a href={WINDOWS_SOURCE.notes} className={styles.linkBtn}>GitHub releases</a></div>
          <div className={styles.guideCard}><div><h3 className={styles.guideTitle}>Version roadmap</h3><p className={styles.guideText}>See supported platforms, release gates and planned features.</p></div><Link href="/#roadmap" className={styles.linkBtn}>View roadmap</Link></div>
        </div>
      </section>
    </div>
  );
}
