import Link from 'next/link';
import {
  BookOpen,
  Globe,
  Monitor,
  ShieldCheck,
  Volume2,
  FolderOpen,
  ExternalLink,
} from 'lucide-react';
import PageHeader from '@/components/PageHeader/PageHeader';
import styles from './page.module.css';

const V26_DESKTOP_SHA256 =
  '9CE2671B1C045ECB7FDEA730F271FF38862C4B46F4F4AD18EFEC1B42CDB5AFB9';
const V26_SERVER_SHA256 =
  '54D04D134DB53326BC35AAD8BDA1B17CF9920FF09DEB5D77D94A85C5EF41BFBC';
const V26_LAUNCHER_SHA256 =
  '5B4141A72BFA6021BBAD5A05EFA90C47700F58AC071D1DB69A3315849C3584C2';

export default function DownloadPage() {
  return (
    <main className={styles.main}>
      <div className="container">
        <PageHeader
          icon={BookOpen}
          title="Download & Install BibleDesk"
          subtitle="Offline-first Windows Beta (source-only Scripture study, ASV & WEB bundled) plus browser PWA."
        />

        <p className={styles.disclaimer}>
          BibleDesk is source-only reference and education — no account is
          required for reading or personal notes, no AI theological
          interpretation is claimed, and unverified texts remain excluded until
          rights are validated.
        </p>

        {/* 1. Windows Beta Portable & First-Run Setup */}
        <section className={`${styles.card} glass-card`}>
          <div className={styles.sectionHeader}>
            <Monitor size={22} className={styles.sectionIcon} />
            <div>
              <h2 className={styles.sectionTitle}>
                Windows Desktop Beta (v26 · x64)
              </h2>
              <span className={styles.sectionTag}>
                Supported: Windows 10 / 11 (64-bit) · Offline-First
              </span>
            </div>
          </div>
          <p className={styles.sectionDesc}>
            The native Rust desktop beta bundles two verified public-domain
            editions (<strong>ASV</strong> and <strong>WEB</strong>) plus STEP
            TAHOT/TAGNT source rows, STEP brief lexicon, OpenBible
            cross-references, STEP TIPNR People &amp; Places, and Easton&rsquo;s
            1897 Dictionary. Run <code>SETUP-BIBLEDESK.cmd</code> to verify
            checksums, choose or create your Library folder, and launch offline
            guest reading while preserving any existing notes.
          </p>
          <ol className={styles.steps}>
            <li>
              <FolderOpen size={14} />{' '}
              <strong>First-run setup &amp; library path:</strong> run{' '}
              <code>SETUP-BIBLEDESK.cmd</code> (or{' '}
              <code>INSTALL-OR-SETUP-BIBLEDESK.ps1</code>) to choose/validate
              your Library location (e.g.{' '}
              <code>Documents\BibleDesk-Library</code>). Existing{' '}
              <code>reading.state</code> and note files are preserved
              automatically.
            </li>
            <li>
              <Volume2 size={14} />{' '}
              <strong>Optional local Kokoro ONNX narrator:</strong> place
              verified local Kokoro-82M v1.0 ONNX assets in{' '}
              <code>models\kokoro</code> (or reuse an existing local PageMaster
              Kokoro runtime). Offline reading works normally without audio if
              the runtime is absent.
            </li>
            <li>
              <ShieldCheck size={14} />{' '}
              <strong>Verify SHA-256 checksums before launch:</strong>
            </li>
          </ol>
          <pre className={styles.codeBlock}>
            <code>{`BibleDesk.exe (130,431,488 bytes)
SHA-256: ${V26_DESKTOP_SHA256}

ChurchService\\bibledesk-church-server.exe (optional local loopback review)
SHA-256: ${V26_SERVER_SHA256}

bibledesk-review-launcher.exe
SHA-256: ${V26_LAUNCHER_SHA256}`}</code>
          </pre>
          <p className={styles.hint}>
            Uninstall cleanly at any time with{' '}
            <code>
              powershell -File INSTALL-OR-SETUP-BIBLEDESK.ps1 -Uninstall
            </code>{' '}
            (your Library notes and highlights are preserved by default).
          </p>
        </section>

        {/* 2. Install Web Reader as PWA */}
        <section className={`${styles.card} glass-card`}>
          <div className={styles.sectionHeader}>
            <Globe size={22} className={styles.sectionIcon} />
            <div>
              <h2 className={styles.sectionTitle}>Web Reader (PWA)</h2>
              <span className={styles.sectionTag}>
                Cross-platform · Browser-local speech option
              </span>
            </div>
          </div>
          <p className={styles.sectionDesc}>
            Use the web reader directly in Chrome, Edge, Safari, or Firefox, or
            install it to your home screen. Web read-aloud uses your
            browser&rsquo;s built-in local speech synthesis when supported
            (separate from the desktop app&rsquo;s local Kokoro ONNX engine).
          </p>
          <Link href="/bible" className={styles.outlineLink}>
            <span>Open the web reader</span>
            <BookOpen size={13} />
          </Link>
        </section>

        <Link
          href="https://github.com/ShadowWalkerNC/BibleDesk"
          className={styles.outlineLink}
        >
          <span>Source repository &amp; verification docs on GitHub</span>
          <ExternalLink size={12} />
        </Link>
      </div>
    </main>
  );
}
