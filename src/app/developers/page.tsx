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
      </header>
      <section className={styles.section}>
        <h2 className={styles.sectionTitle}>Contribute to the project</h2>
        <p>Review the existing source, edition provenance and release notes. Help verify accessibility, offline reading, data rights and rebuildable packages. Do not add unlicensed Scripture or share private study data.</p>
        <div className={styles.cardGrid}>
          <div className={styles.guideCard}><div><h3 className={styles.guideTitle}>Project source</h3><p className={styles.guideText}>Review the repository and contribution guidelines before proposing a change.</p></div><a href="https://github.com/ShadowWalkerNC/BibleDesk" className={styles.linkBtn}>GitHub repository</a></div>
          <div className={styles.guideCard}><div><h3 className={styles.guideTitle}>Version 1 for Windows</h3><p className={styles.guideText}>Test offline guest reading on Windows. Use a disposable library and fictional examples in reports.</p></div><Link href="/download" className={styles.linkBtn}>Download and verify</Link></div>
          <div className={styles.guideCard}><div><h3 className={styles.guideTitle}>Release notes</h3><p className={styles.guideText}>Match the tag and filename to the download page. The web service version is separate from the Windows version.</p></div><a href="https://github.com/ShadowWalkerNC/BibleDesk/releases" className={styles.linkBtn}>GitHub releases</a></div>
          <div className={styles.guideCard}><div><h3 className={styles.guideTitle}>Version roadmap</h3><p className={styles.guideText}>See supported platforms, release gates and planned features.</p></div><Link href="/#roadmap" className={styles.linkBtn}>View roadmap</Link></div>
        </div>
      </section>
    </div>
  );
}
