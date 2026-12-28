'use client';

import Link from 'next/link';
import {
  BookOpen,
  Download,
  ShieldCheck,
  Users,
  Code2,
  Volume2,
  FolderOpen,
  CheckCircle2,
  Clock,
  MessageSquare,
  ExternalLink,
} from 'lucide-react';
import styles from './MarketingShowcase.module.css';

export const V26_RELEASE_URL =
  'https://github.com/ShadowWalkerNC/BibleDesk/releases/download/v1.0.0-beta.26/BibleDesk-v26-Windows-x64-Portable.zip';
export const V26_ZIP_SHA256 =
  '166C13B0A55B99337EA1970E8312828E819572C58E3DE6344E504664D5ACAD27';
export const V26_EXE_SHA256 =
  '9CE2671B1C045ECB7FDEA730F271FF38862C4B46F4F4AD18EFEC1B42CDB5AFB9';
export const V26_SERVER_SHA256 =
  '54D04D134DB53326BC35AAD8BDA1B17CF9920FF09DEB5D77D94A85C5EF41BFBC';

const SHOTS = [
  {
    src: '/screenshots/01_v26_1280x720_slim_rail.png',
    alt: 'BibleDesk v26 Windows reader at 1280x720 with default slim navy rail and warm cream reading canvas',
    caption: 'Calm single-pane reading at 1280×720 — default slim navy rail, warm cream paper, Genesis 1:1 (ASV).',
  },
  {
    src: '/screenshots/05_v26_1280x720_right_study_guide.png',
    alt: 'BibleDesk v26 with dedicated right-hand Study Guide drawer open beside Genesis 1:1',
    caption: 'On-demand right-hand Study Guide drawer (Esc to close) while Scripture stays central.',
  },
  {
    src: '/screenshots/06_v26_1280x720_kokoro_read_aloud.png',
    alt: 'BibleDesk v26 Local Kokoro ONNX read-aloud controls',
    caption: 'Optional local Kokoro-82M ONNX read-aloud (offline, no cloud text transfer, no Device Voice fallback).',
  },
  {
    src: '/screenshots/02_v26_wide_slim_rail.png',
    alt: 'BibleDesk v26 wide desktop view with expanded File, View, Study, Preferences menu bar',
    caption: 'Wide desktop view with File / View / Study / Preferences menu hierarchy and expandable navy rail.',
  },
];

export default function MarketingShowcase() {
  return (
    <div className={styles.page}>
      {/* Clean Navy Top Bar */}
      <header className={styles.topBar}>
        <div className={styles.topBarInner}>
          <Link href="/" className={styles.brand}>
            <span className={styles.brandMark} aria-hidden="true">✦</span>
            <span className={styles.brandText}>Bible<span>Desk</span></span>
            <span className={styles.brandBadge}>v1.0.0-beta.26</span>
          </Link>
          <nav className={styles.topNav} aria-label="Primary">
            <a href="#readers" className={styles.topLink}>Readers</a>
            <a href="#churches" className={styles.topLink}>Churches</a>
            <a href="#developers" className={styles.topLink}>Developers</a>
            <Link href="/download" className={styles.topLink}>Download</Link>
            <Link href="/bible" className={styles.topCta}>
              <BookOpen size={15} />
              <span>Open Web App</span>
            </Link>
          </nav>
        </div>
      </header>

      {/* Hero */}
      <section className={styles.hero}>
        <div className={styles.heroInner}>
          <p className={styles.kicker}>Offline-First · Source-Only Scripture Study</p>
          <h1 className={styles.heroTitle}>
            Calm Scripture reading, <em>without the clutter.</em>
          </h1>
          <p className={styles.heroSubtitle}>
            BibleDesk pairs a fast, offline-first Windows desktop reader (ASV &amp; WEB bundled with
            STEP lexicons, OpenBible cross-references, TIPNR People &amp; Places, and Easton&rsquo;s
            1897 Dictionary) with a clean responsive web reader. No required account, no ads, and
            no invented AI theological claims.
          </p>
          <div className={styles.heroActions}>
            <a href={V26_RELEASE_URL} className={styles.primaryBtn}>
              <Download size={17} />
              <span>Download Windows Beta (v26)</span>
            </a>
            <Link href="/bible" className={styles.secondaryBtn}>
              <BookOpen size={17} />
              <span>Open Web App</span>
            </Link>
            <Link href="/download" className={styles.ghostLink}>
              Checksums &amp; setup guide →
            </Link>
          </div>
          <p className={styles.hashLine}>
            Windows 10/11 (x64) · Portable ZIP (82.9 MB) · SHA-256:{' '}
            <code>{V26_ZIP_SHA256.slice(0, 16)}…{V26_ZIP_SHA256.slice(-8)}</code>
          </p>
        </div>
      </section>

      {/* Genuine v26 Screenshots */}
      <section className={styles.section} aria-labelledby="shots-heading">
        <div className={styles.sectionInner}>
          <h2 id="shots-heading" className={styles.sectionTitle}>
            Genuine Windows v26 Screenshots
          </h2>
          <p className={styles.sectionLead}>
            Captured directly from the verified Windows x64 beta window on disposable review
            profiles — zero mockups, zero desktop overlays, zero private data.
          </p>
          <div className={styles.shotGrid}>
            {SHOTS.map((shot) => (
              <figure key={shot.src} className={styles.shotCard}>
                <img
                  src={shot.src}
                  alt={shot.alt}
                  className={styles.shotImg}
                  loading="lazy"
                />
                <figcaption className={styles.shotCaption}>{shot.caption}</figcaption>
              </figure>
            ))}
          </div>
        </div>
      </section>

      {/* Readers / Churches / Developers */}
      <section className={styles.sectionAlt} id="readers">
        <div className={styles.sectionInner}>
          <div className={styles.audienceGrid}>
            <article className={styles.audienceCard}>
              <BookOpen size={22} className={styles.cardIcon} />
              <h3>For Readers</h3>
              <p>
                Warm cream paper, quiet serif typography, default slim collapsible navy rail, and
                an on-demand right-hand Study Guide drawer. Personal notes, highlights, and
                bookmarks stay strictly on your device unless you choose to sign in on the web.
              </p>
              <ul className={styles.bulletList}>
                <li>ASV &amp; WEB public-domain texts bundled 100% offline</li>
                <li>Optional local Kokoro ONNX read-aloud (Windows desktop)</li>
                <li>First-run setup lets you choose &amp; validate your Library folder</li>
              </ul>
            </article>

            <article className={styles.audienceCard} id="churches">
              <Users size={22} className={styles.cardIcon} />
              <h3>For Churches (Optional Beta)</h3>
              <p>
                Include an optional self-hosted local Church service (<code>bibledesk-church-server.exe</code>)
                for loopback review. Reading and private study never depend on a church server.
              </p>
              <ul className={styles.bulletList}>
                <li>Fail-closed JSON API (HTTP 404 when unauthenticated)</li>
                <li>Owner/Member roles, explicit invite consent, scoped feed</li>
                <li>Public/LAN multi-site church hosting deferred to V2+</li>
              </ul>
            </article>

            <article className={styles.audienceCard} id="developers">
              <Code2 size={22} className={styles.cardIcon} />
              <h3>For Developers</h3>
              <p>
                Inspect source code, provenance manifests, and SHA-256 verification scripts in the
                open repository. Contributions keep licensed corpora cleanly separated and preserve
                local-first safety boundaries.
              </p>
              <ul className={styles.bulletList}>
                <li>Rust native desktop (<code>eframe</code>/<code>egui</code>) + optional SQLite server</li>
                <li>Next.js 16 responsive web reader &amp; PostgreSQL API</li>
                <li>Native Windows CMD installer (no PowerShell bypass flags)</li>
              </ul>
            </article>
          </div>
        </div>
      </section>

      {/* Supported vs Deferred */}
      <section className={styles.section} aria-labelledby="matrix-heading">
        <div className={styles.sectionInner}>
          <h2 id="matrix-heading" className={styles.sectionTitle}>
            Honest Platform &amp; Feature Status (V1 Beta)
          </h2>
          <div className={styles.statusGrid}>
            <div className={styles.statusBox}>
              <h3 className={styles.statusHeadingOk}>
                <CheckCircle2 size={18} />
                <span>Verified in V1 Beta</span>
              </h3>
              <ul className={styles.bulletList}>
                <li><strong>Windows 10/11 (x64):</strong> Portable ZIP + safe CMD setup/uninstall preserving Library notes</li>
                <li><strong>Responsive Web Reader:</strong> Desktop 1280×720+ and mobile 320–430px (<code>/bible</code>)</li>
                <li><strong>7 Offline Packs (Windows):</strong> ASV, WEB, STEP TAHOT/TAGNT, brief lexicon, OpenBible xrefs, TIPNR, Easton&rsquo;s 1897</li>
                <li><strong>Local Kokoro ONNX Narrator:</strong> Windows desktop when verified local runtime is installed (zero cloud transfer)</li>
                <li><strong>Browser Speech (Web):</strong> User-initiated local browser synthesis when supported</li>
              </ul>
            </div>
            <div className={styles.statusBox}>
              <h3 className={styles.statusHeadingLater}>
                <Clock size={18} />
                <span>Deferred / Not Shipped Yet (V2+)</span>
              </h3>
              <ul className={styles.bulletList}>
                <li>macOS and Linux native desktop installers</li>
                <li>Signed Android/iOS app-store releases &amp; TV hardware builds</li>
                <li>Public/LAN church hosting, casting, &amp; deeper sermon/prayer expansion</li>
                <li>Unverified KJV or held commentary locator packs (excluded until rights review)</li>
                <li>No automatic AI theological interpretation claimed in the native reader</li>
              </ul>
            </div>
          </div>
        </div>
      </section>

      {/* Verification & Privacy / Feedback */}
      <section className={styles.sectionAlt}>
        <div className={styles.sectionInner}>
          <div className={styles.bottomGrid}>
            <div className={styles.infoCard}>
              <h3><ShieldCheck size={18} /> Verified Download Integrity</h3>
              <p>Verify checksums before running <code>SETUP-BIBLEDESK.cmd</code>:</p>
              <pre className={styles.codeBox}>
{`ZIP:    ${V26_ZIP_SHA256}
EXE:    ${V26_EXE_SHA256}
SERVER: ${V26_SERVER_SHA256}`}
              </pre>
              <div className={styles.inlineLinks}>
                <a href={V26_RELEASE_URL} className={styles.inlineBtn}>
                  <Download size={14} /> Download ZIP
                </a>
                <Link href="/download" className={styles.inlineLink}>
                  <FolderOpen size={14} /> Setup &amp; Library Guide
                </Link>
              </div>
            </div>

            <div className={styles.infoCard}>
              <h3><MessageSquare size={18} /> Privacy &amp; Feedback</h3>
              <p>
                BibleDesk never auto-posts your notes, reading history, or private church records.
                Local Windows study stays on your chosen Library folder. Report bugs or suggestions
                manually on GitHub — review what you share before submitting.
              </p>
              <div className={styles.inlineLinks}>
                <a
                  href="https://github.com/ShadowWalkerNC/BibleDesk/issues/new"
                  target="_blank"
                  rel="noopener noreferrer"
                  className={styles.inlineLink}
                >
                  Open manual GitHub Issue <ExternalLink size={13} />
                </a>
                <Link href="/login" className={styles.inlineLink}>
                  Optional web sign-in / signup →
                </Link>
              </div>
              <p className={styles.noteLine}>
                <Volume2 size={13} /> Desktop Kokoro ONNX requires optional local model assets; offline reading works without audio.
              </p>
            </div>
          </div>
        </div>
      </section>

      <footer className={styles.footer}>
        <div className={styles.footerInner}>
          <span>BibleDesk · Source-Only Scripture Study · Zero Ads</span>
          <div className={styles.footerLinks}>
            <Link href="/bible">Open Web App</Link>
            <Link href="/download">Downloads</Link>
            <Link href="/developers">Developers</Link>
            <a href="https://github.com/ShadowWalkerNC/BibleDesk" target="_blank" rel="noopener noreferrer">
              GitHub
            </a>
          </div>
        </div>
      </footer>
    </div>
  );
}
