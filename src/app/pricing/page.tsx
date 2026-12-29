import Link from 'next/link';
import styles from './page.module.css';

export default function PricingPage() {
  return (
    <main className={styles.container}>
      <section className={styles.hero}>
        <h1 className={styles.title}>Free Scripture reading</h1>
        <p className={styles.subtitle}>No account or payment is required for basic Scripture reading. The Version 1 Windows baseline is available without a subscription.</p>
        <div className={styles.faqGrid}>
          <div className={styles.faqCard}><h4>Version 1 for Windows</h4><p>Offline ASV and WEB, local personal study tools and optional local narration with a verified runtime.</p><Link href="/download">Download and check setup requirements</Link></div>
          <div className={styles.faqCard}><h4>Planned online reader</h4><p>A new Rust-backed reader is planned behind this same website domain, with guest reading and optional sign-in. The existing Next.js reader is transitional; verified opt-in cross-device sync is not released.</p><Link href="/#roadmap">View the roadmap</Link></div>
          <div className={styles.faqCard}><h4>Future services</h4><p>Church hosting, additional supported platforms and rights-cleared study resources are planned. Availability and any service costs will be documented when verified.</p><Link href="/#roadmap">See the version roadmap</Link></div>
        </div>
      </section>
    </main>
  );
}
