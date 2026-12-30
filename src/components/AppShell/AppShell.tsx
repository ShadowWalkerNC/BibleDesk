'use client';

import { useState, useEffect } from 'react';
import { usePathname } from 'next/navigation';
import PublicShell from '@/components/MarketingShowcase/PublicShell';
import Sidebar from '@/components/Sidebar/Sidebar';
import SlashCommandPalette from '@/components/SlashCommandPalette/SlashCommandPalette';
import styles from './AppShell.module.css';

export default function AppShell({ children }: { children: React.ReactNode }) {
  // Default to slim collapsed navy rail matching native BibleDesk v26
  const [collapsed, setCollapsed] = useState(true);
  const pathname = usePathname();
  const isTv = pathname?.startsWith('/tv') ?? false;
  const isPublicPage = ['/', '/download', '/developers', '/feedback', '/privacy', '/terms', '/telemetry', '/pricing', '/system'].includes(pathname);

  useEffect(() => {
    if (isTv || isPublicPage) return;
    try {
      const saved = window.localStorage.getItem('bibledesk_nav_expanded');
      if (saved === 'true' && window.innerWidth >= 1024) {
        setCollapsed(false);
      } else {
        setCollapsed(true);
      }
    } catch {
      setCollapsed(true);
    }
  }, [isTv, isPublicPage]);

  function handleToggle() {
    setCollapsed((prev) => {
      const next = !prev;
      try {
        window.localStorage.setItem('bibledesk_nav_expanded', String(!next));
      } catch {
        // ignore storage errors
      }
      return next;
    });
  }

  if (isPublicPage) return <PublicShell>{children}</PublicShell>;

  if (isTv) {
    return (
      <main id="main-content" className={styles.fullBleed}>
        {children}
      </main>
    );
  }

  return (
    <div className={styles.shell}>
      <a href="#main-content" className={styles.skipLink}>
        Skip to content
      </a>
      <Sidebar collapsed={collapsed} onToggle={handleToggle} />
      <main
        className={`${styles.main} ${collapsed ? styles.mainCollapsed : ''}`}
        id="main-content"
      >
        {children}
      </main>
      <SlashCommandPalette />
    </div>
  );
}
