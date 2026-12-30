'use client';

import Link from 'next/link';
import { usePathname, useRouter } from 'next/navigation';
import { useState, useEffect } from 'react';
import {
  BookOpen,
  Search,
  ChevronLeft,
  ChevronRight,
  LogIn,
  LogOut,
  User,
  Sparkles,
  Download,
  Menu,
  X,
  Layers,
  Globe,
  Code,
  ShieldCheck,
  Crown,
  Compass,
  Activity,
} from 'lucide-react';
import { getAuthUser, isLocalStudyProfileEnabled, signOutLocal, subscribeAuth } from '@/lib/client-auth';
import QuickJumpModal from '@/components/QuickJumpModal/QuickJumpModal';
import styles from './Sidebar.module.css';

const STUDY_LINKS = [
  { href: '/bible',            label: 'Study Desk',     icon: BookOpen },
  { href: '/study-resources',  label: 'Study Resources', icon: Layers },
];

const CHURCH_LINKS = [
  { href: '/prayer',    label: 'Prayer Atlas',  icon: Globe },
];

const TOOL_LINKS = [
  { href: '/system',    label: 'System Health & Recovery', icon: Activity },
  { href: '/pricing',   label: 'Free Access', icon: Crown },
  { href: '/developers',label: 'Developers & SDK', icon: Code },
  { href: '/download',  label: 'Install App',   icon: Download },
];

// C01: /mod has no usable client-side role check (src/lib/mod-auth.ts is
// server-only), so the link is rendered for everyone and the /mod page itself
// gates: non-moderators see "Access Denied". Do not rely on this link for
// authorization — the /api/mod/* routes enforce it server-side.
const MOD_LINKS = [
  { href: '/mod', label: 'Moderation', icon: ShieldCheck },
];

interface SidebarProps {
  collapsed: boolean;
  onToggle: () => void;
}

export default function Sidebar({ collapsed, onToggle }: SidebarProps) {
  const pathname = usePathname();
  const router = useRouter();
  const [user, setUser] = useState<any>(null);
  const [isJumpOpen, setIsJumpOpen] = useState(false);
  const [isMobileMenuOpen, setIsMobileMenuOpen] = useState(false);


  // Auth state
  useEffect(() => {
    function checkUser() {
      const sessionUser = getAuthUser();
      if (sessionUser) {
        setUser(sessionUser);
        return;
      }
      if (isLocalStudyProfileEnabled() && typeof window !== 'undefined') {
        const local = localStorage.getItem('bibledesk_local_user');
        if (local) {
          try {
            setUser(JSON.parse(local));
          } catch {
            setUser(null);
          }
          return;
        }
      }
      setUser(null);
    }

    checkUser();
    return subscribeAuth(checkUser);
  }, []);

  // Ctrl+K shortcut
  useEffect(() => {
    const handler = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key === 'k') {
        e.preventDefault();
        setIsJumpOpen(true);
      }
    };
    document.addEventListener('keydown', handler);
    return () => document.removeEventListener('keydown', handler);
  }, []);

  // Close mobile drawer on route change
  useEffect(() => {
    setIsMobileMenuOpen(false);
  }, [pathname]);

  async function handleSignOut() {
    signOutLocal();
    setUser(null);
    router.push('/');
    router.refresh();
  }

  function isActive(href: string) {
    return pathname.startsWith(href);
  }

  function NavItem({ href, label, icon: Icon }: { href: string; label: string; icon: any }) {
    const active = isActive(href);
    return (
      <Link
        href={href}
        className={`${styles.navItem} ${active ? styles.navItemActive : ''}`}
        aria-current={active ? 'page' : undefined}
        title={collapsed ? label : undefined}
      >
        <Icon size={18} className={styles.navIcon} />
        {!collapsed && <span className={styles.navLabel}>{label}</span>}
        {active && <span className={styles.activeIndicator} aria-hidden="true" />}
      </Link>
    );
  }

  return (
    <>
      {/* ── Desktop Sidebar ────────────────────────────────────────── */}
      <aside className={`${styles.sidebar} ${collapsed ? styles.sidebarCollapsed : ''}`}>
        {/* Logo */}
        <div className={styles.logoRow}>
          <Link href="/" className={styles.logo} aria-label="BibleDesk Home">
            <img src="/brand/icon-white.svg" alt="" aria-hidden="true" width={28} height={28} className={styles.logoIcon} />
            {!collapsed && (
              <img src="/brand/wordmark-white.svg" alt="" aria-hidden="true" width={100} height={28} className={styles.logoText} />
            )}
          </Link>
          <button
            className={styles.collapseBtn}
            onClick={onToggle}
            aria-label={collapsed ? 'Expand sidebar' : 'Collapse sidebar'}
          >
            {collapsed ? <ChevronRight size={14} /> : <ChevronLeft size={14} />}
          </button>
        </div>

        {/* Quick Jump */}
        <button
          className={styles.quickJump}
          onClick={() => setIsJumpOpen(true)}
          aria-label="Jump to book or chapter (Ctrl+K)"
          title="Jump to book or chapter (Ctrl+K)"
        >
          <Search size={15} className={styles.navIcon} />
          {!collapsed && (
            <>
              <span className={styles.quickJumpLabel}>Jump to passage…</span>
              <kbd className={styles.quickJumpKbd}>⌘K</kbd>
            </>
          )}
        </button>

        {/* Nav sections */}
        <nav className={styles.nav} aria-label="Main navigation">
          {!collapsed && <p className={styles.sectionLabel}>Study</p>}
          {STUDY_LINKS.map(link => <NavItem key={link.href} {...link} />)}

          {!collapsed && <p className={styles.sectionLabel}>Church</p>}
          {CHURCH_LINKS.map(link => <NavItem key={link.href} {...link} />)}

          {!collapsed && <p className={styles.sectionLabel}>Tools</p>}
          {TOOL_LINKS.map(link => <NavItem key={link.href} {...link} />)}

          {!collapsed && <p className={styles.sectionLabel}>Moderation</p>}
          {MOD_LINKS.map(link => <NavItem key={link.href} {...link} />)}

          <button
            className={styles.navItem}
            onClick={() => {
              if (pathname !== '/bible') {
                router.push('/bible?tour=1');
              } else {
                window.dispatchEvent(new CustomEvent('bibledesk:open-onboarding'));
              }
            }}
            title={collapsed ? 'Study Tour' : undefined}
            style={{ width: '100%', background: 'transparent', border: 'none', cursor: 'pointer', textAlign: 'left' }}
          >
            <Compass size={18} className={styles.navIcon} />
            {!collapsed && <span className={styles.navLabel}>Study Tour</span>}
          </button>
        </nav>

        {/* Footer: Account */}
        <div className={styles.sidebarFooter}>

          {user ? (
            <div className={styles.userRow}>
              <div className={styles.userAvatar} aria-hidden="true">
                <User size={14} />
              </div>
              {!collapsed && (
                <div className={styles.userMeta}>
                  <span className={styles.userName}>
                    {user.name || user.user_metadata?.name || user.email?.split('@')[0]}
                  </span>
                  <Link
                    href="/pricing"
                    className={styles.tierBadgeFree}
                    title="Free Scripture reading"
                  >
                    Free
                  </Link>
                </div>
              )}
              <button
                onClick={handleSignOut}
                className={styles.signOutBtn}
                aria-label="Sign Out"
                title="Sign Out"
              >
                <LogOut size={14} />
              </button>
            </div>
          ) : (
            <Link href="/login" className={styles.signInBtn} title="Sign In">
              <LogIn size={15} />
              {!collapsed && <span>Sign In</span>}
            </Link>
          )}
        </div>
      </aside>

      {/* ── Mobile Bottom Navigation Rail ─────────────────────────── */}
      <nav className={styles.mobileNav} aria-label="Mobile navigation">
        <Link
          href="/bible"
          className={`${styles.mobileNavItem} ${isActive('/bible') ? styles.mobileNavItemActive : ''}`}
          aria-current={isActive('/bible') ? 'page' : undefined}
        >
          <BookOpen size={20} />
          <span>Study</span>
        </Link>
        <Link
          href="/prayer"
          className={`${styles.mobileNavItem} ${isActive('/prayer') ? styles.mobileNavItemActive : ''}`}
          aria-current={isActive('/prayer') ? 'page' : undefined}
        >
          <Globe size={20} />
          <span>Prayer</span>
        </Link>
        <button
          className={`${styles.mobileNavItem} ${isMobileMenuOpen ? styles.mobileNavItemActive : ''}`}
          onClick={() => setIsMobileMenuOpen(!isMobileMenuOpen)}
          aria-label="All Tools, Administration and Account"
        >
          <Menu size={20} />
          <span>More</span>
        </button>
      </nav>

      {/* ── Full Mobile Menu Sheet / Drawer (Shows ALL pages) ─────── */}
      {isMobileMenuOpen && (
        <div className={styles.mobileDrawerOverlay} onClick={() => setIsMobileMenuOpen(false)}>
          <div className={styles.mobileDrawerContent} onClick={(e) => e.stopPropagation()}>
            <div className={styles.mobileDrawerHandleBar}>
              <div className={styles.mobileDrawerHandle} />
            </div>
            <div className={styles.mobileDrawerHeader}>
              <div className={styles.mobileDrawerBrand}>
                <img src="/brand/icon-white.svg" alt="" aria-hidden="true" width={28} height={28} className={styles.logoIcon} />
                <img src="/brand/wordmark-white.svg" alt="BibleDesk" width={100} height={28} className={styles.logoText} />
              </div>
              <button
                className={styles.mobileDrawerCloseBtn}
                onClick={() => setIsMobileMenuOpen(false)}
                aria-label="Close menu"
              >
                <X size={20} />
              </button>
            </div>

            {/* Quick Jump Bar */}
            <button
              className={styles.mobileQuickJumpBtn}
              onClick={() => {
                setIsMobileMenuOpen(false);
                setIsJumpOpen(true);
              }}
            >
              <Search size={16} />
              <span>Jump to book, chapter, or verse...</span>
            </button>

            {/* Categorized Full Links */}
            <div className={styles.mobileDrawerLinks}>
              <div className={styles.mobileCategory}>
                <span className={styles.mobileCategoryTitle}>Scripture &amp; Study</span>
                <div className={styles.mobileCategoryGrid}>
                  {STUDY_LINKS.map(({ href, label, icon: Icon }) => (
                    <Link
                      key={href}
                      href={href}
                      className={`${styles.mobileCategoryCard} ${isActive(href) ? styles.mobileCategoryCardActive : ''}`}
                      aria-current={isActive(href) ? 'page' : undefined}
                      onClick={() => setIsMobileMenuOpen(false)}
                    >
                      <Icon size={18} className={styles.mobileCategoryIcon} />
                      <span>{label}</span>
                    </Link>
                  ))}
                </div>
              </div>

              <div className={styles.mobileCategory}>
                <span className={styles.mobileCategoryTitle}>Church &amp; Community</span>
                <div className={styles.mobileCategoryGrid}>
                  {CHURCH_LINKS.map(({ href, label, icon: Icon }) => (
                    <Link
                      key={href}
                      href={href}
                      className={`${styles.mobileCategoryCard} ${isActive(href) ? styles.mobileCategoryCardActive : ''}`}
                      aria-current={isActive(href) ? 'page' : undefined}
                      onClick={() => setIsMobileMenuOpen(false)}
                    >
                      <Icon size={18} className={styles.mobileCategoryIcon} />
                      <span>{label}</span>
                    </Link>
                  ))}
                </div>
              </div>

              <div className={styles.mobileCategory}>
                <span className={styles.mobileCategoryTitle}>Tools &amp; Knowledge</span>
                <div className={styles.mobileCategoryGrid}>
                  {TOOL_LINKS.map(({ href, label, icon: Icon }) => (
                    <Link
                      key={href}
                      href={href}
                      className={`${styles.mobileCategoryCard} ${isActive(href) ? styles.mobileCategoryCardActive : ''}`}
                      aria-current={isActive(href) ? 'page' : undefined}
                      onClick={() => setIsMobileMenuOpen(false)}
                    >
                      <Icon size={18} className={styles.mobileCategoryIcon} />
                      <span>{label}</span>
                    </Link>
                  ))}
                </div>
              </div>

              <div className={styles.mobileCategory}>
                <span className={styles.mobileCategoryTitle}>Moderation</span>
                <div className={styles.mobileCategoryGrid}>
                  {MOD_LINKS.map(({ href, label, icon: Icon }) => (
                    <Link
                      key={href}
                      href={href}
                      className={`${styles.mobileCategoryCard} ${isActive(href) ? styles.mobileCategoryCardActive : ''}`}
                      aria-current={isActive(href) ? 'page' : undefined}
                      onClick={() => setIsMobileMenuOpen(false)}
                    >
                      <Icon size={18} className={styles.mobileCategoryIcon} />
                      <span>{label}</span>
                    </Link>
                  ))}
                </div>
              </div>
            </div>

            {/* Mobile Footer Actions (API Key, Integrations, Auth) */}
            <div className={styles.mobileDrawerFooter}>

              {user ? (
                <div className={styles.mobileUserRow}>
                  <div className={styles.userAvatar}><User size={14} /></div>
                  <div className={styles.userMeta}>
                    <span className={styles.userName}>{user.name || user.user_metadata?.name || user.email?.split('@')[0]}</span>
                    <Link
                      href="/pricing"
                      className={styles.tierBadgeFree}
                      onClick={() => setIsMobileMenuOpen(false)}
                      title="Free Scripture reading"
                    >
                      Free
                    </Link>
                  </div>
                  <button onClick={handleSignOut} className={styles.signOutBtn} title="Sign Out">
                    <LogOut size={14} />
                  </button>
                </div>
              ) : (
                <Link
                  href="/login"
                  className={styles.mobileSignInBtn}
                  onClick={() => setIsMobileMenuOpen(false)}
                >
                  <LogIn size={16} />
                  <span>Sign In</span>
                </Link>
              )}
            </div>
          </div>
        </div>
      )}

      <QuickJumpModal isOpen={isJumpOpen} onClose={() => setIsJumpOpen(false)} />
    </>
  );
}
