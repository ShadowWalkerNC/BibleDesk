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
            <a href="#roadmap" className={styles.topLink}>Roadmap</a>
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
          <p className={styles.kicker}>Bible study on the web and Windows</p>
          <h1 className={styles.heroTitle}>
            Calm Scripture reading, <em>without the clutter.</em>
          </h1>
          <p className={styles.heroSubtitle}>
            Open a passage in your browser without an account. On Windows, read ASV and WEB offline
            and explore word studies, cross-references and places alongside the text.
          </p>
          <div className={styles.heroActions}>
            <a href={V26_RELEASE_URL} className={styles.primaryBtn}>
              <Download size={17} />
              <span>Download Windows ZIP (v26)</span>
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
            Windows 10/11 (x64) · Portable ZIP (82.9 MiB) · SHA-256:{' '}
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
                bookmarks in the Windows ZIP stay on your device. Web account connection and sync are still under review.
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
                <li>Responsive web reader today; one shared Rust core and server planned</li>
                <li>Verified portable ZIP with CMD setup; installer wizard in testing</li>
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
                <li>Study tools retrieve and cite source material rather than interpret Scripture</li>
              </ul>
            </div>
          </div>
        </div>
      </section>

      {/* Public release roadmap: milestones, not promised release dates. */}
      <section className={styles.sectionAlt} id="roadmap" aria-labelledby="roadmap-heading">
        <div className={styles.sectionInner}>
          <h2 id="roadmap-heading" className={styles.sectionTitle}>Version roadmap: V1 to V5</h2>
          <p className={styles.sectionLead}>
            BibleDesk is a local-first Scripture study project. The current public Windows download is
            v1.0.0-beta.26; the responsive web reader is available now. A stable V1 release has not
            shipped. The beta.27 Windows installer is being tested, not offered as a public download.
            Future milestones are plans, not release dates or guarantees.
          </p>
          <div className={styles.audienceGrid}>
            <article className={styles.audienceCard}>
              <h3>V1 · Reader foundation</h3>
              <p><strong>Public beta available; stable release in progress.</strong></p>
              <ul className={styles.bulletList}>
                <li>Windows x64 and browser reading, search, notes and source-backed study.</li>
                <li>V1 installer: verified clean install, upgrade and uninstall while preserving your library.</li>
                <li>V1.1: shared study experience, editions and accessibility; V1.2: canonical Rust server and explicit opt-in sync.</li>
                <li>V1.3: Linux and macOS packages only after real device tests.</li>
                <li>Planned check for updates with stable/beta channels, verified downloads and deferral; no forced updates.</li>
              </ul>
            </article>
            <article className={styles.audienceCard}>
              <h3>V2 · Churches and libraries</h3>
              <p><strong>Planned.</strong> Local or hosted church service with separate data, invitations and roles.</p>
              <ul className={styles.bulletList}>
                <li>Groups, pastor-published resources, sermon scheduling, consent-based prayer and approved casting.</li>
                <li>V2.1: additional Bible editions only when exact source and permissions are confirmed.</li>
                <li>Secure backup and restore, privacy and measured pilot acceptance before broader availability.</li>
              </ul>
            </article>
            <article className={styles.audienceCard}>
              <h3>V3 · Mobile and displays</h3>
              <p><strong>Planned.</strong> Installable offline-capable web app, Android and later iOS and TV.</p>
              <ul className={styles.bulletList}>
                <li>Use the shared Rust core and versioned server contract, with offline personal study.</li>
                <li>Signed platform builds, accessible touch and display controls, real-device update tests.</li>
              </ul>
            </article>
            <article className={styles.audienceCard}>
              <h3>V4 · Deeper learning</h3>
              <p><strong>Planned.</strong> Guided study, devotionals, pronunciation, original-language resources, maps, history and study worksheets.</p>
              <ul className={styles.bulletList}>
                <li>Evidence-linked knowledge and concordance tools with clear source attribution and uncertainty.</li>
                <li>Learning modes that keep Scripture central and do not invent interpretations.</li>
              </ul>
            </article>
            <article className={styles.audienceCard}>
              <h3>V5 · Reliable operations and community</h3>
              <p><strong>Planned.</strong> Reproducible builds, signed updates, reliable recovery, monitored deployments and approved community integrations.</p>
              <ul className={styles.bulletList}>
                <li>Privacy-preserving feedback, contributor support and release notes tied to verified artifacts.</li>
                <li>Discord and other project channels only after secure integration and approval.</li>
              </ul>
            </article>
          </div>
          <p className={styles.sectionLead} style={{ marginTop: '1.25rem' }}>
            The hosted reader currently uses a transitional web backend. The production Rust server and
            cross-device sync are not released. Guest Scripture study does not need an account.
            The optional local Church service is a loopback beta, not public church hosting.
          </p>
          <div className={styles.inlineLinks}>
            <Link href="/download" className={styles.inlineBtn}>Current download and setup</Link>
            <a href="https://github.com/ShadowWalkerNC/BibleDesk/releases/tag/v1.0.0-beta.26" className={styles.inlineLink}>Current beta release notes</a>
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
                Prepare an email with a short description and optional steps. Review it before sending
                from your email app. BibleDesk attaches no notes, reading history or account details.
              </p>
              <div className={styles.inlineLinks}>
                <Link href="/feedback" className={styles.inlineLink}>Help / Feedback</Link>
                <Link href="/login" className={styles.inlineLink}>
                  Web sign-in (legacy preview) →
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
            <Link href="/feedback">Feedback</Link>
            <a href="#roadmap">Roadmap</a>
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
