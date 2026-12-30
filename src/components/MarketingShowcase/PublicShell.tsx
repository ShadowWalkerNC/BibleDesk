import type { ReactNode } from 'react';
import Link from 'next/link';
import { Download } from 'lucide-react';
import styles from './MarketingShowcase.module.css';

export default function PublicShell({ children }: { children: ReactNode }) {
  return (
    <div className={styles.page}>
      <a href="#main-content" className={styles.skip}>Skip to content</a>
      <header className={styles.header}>
        <div className={styles.headerInner}>
          <Link href="/" className={styles.brand} aria-label="BibleDesk home">
            <img src="/brand/icon-white.svg" alt="" aria-hidden="true" width={36} height={36} className={styles.mark} />
            <img src="/brand/wordmark-white.svg" alt="" aria-hidden="true" width={116} height={32} className={styles.wordmark} />
          </Link>
          <nav className={styles.nav} aria-label="Main navigation">
            <a href="/#experience">Product</a>
            <a href="/#roadmap">Roadmap</a>
            <a href="/#community">Community</a>
            <Link href="/developers">Developers</Link>
          </nav>
          <Link href="/download" className={styles.headerDownload}><Download size={15} /> Download</Link>
        </div>
      </header>
      <main id="main-content" tabIndex={-1}>{children}</main>
    </div>
  );
}
