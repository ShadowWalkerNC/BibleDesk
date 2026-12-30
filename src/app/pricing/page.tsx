import release from '../../../docs/windows-1.0.1.json';
import Link from 'next/link';
import styles from './page.module.css';

export default function PricingPage() {
  return (
    <div className={styles.container}>
      <section className={styles.hero}>
        <h1 className={styles.title}>Free Scripture reading</h1>
        <p className={styles.subtitle}>No account or payment is required for basic Scripture reading. BibleDesk {release.version} for Windows is available without a subscription.</p>
        <div className={styles.faqGrid}>
          <div className={styles.faqCard}><h4>Version 1 for Windows</h4><p>Read WEB Classic offline with local study tools. Setup offers four additional editions.</p><Link href="/download">Download and check setup requirements</Link></div>
          <div className={styles.faqCard}><h4>Free guest web reader</h4><p>Read and search online now without an account. The new Rust service and optional desktop sync are still in development.</p><Link href="/bible">Open web reader</Link></div>
          <div className={styles.faqCard}><h4>Future services</h4><p>Church hosting, additional supported platforms and rights-cleared study resources are planned. Availability and any service costs will be documented when verified.</p><Link href="/#roadmap">See the version roadmap</Link></div>
        </div>
      </section>
    </div>
  );
}
