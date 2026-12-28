import Link from 'next/link';
import {
  BookOpen,
  Download,
  Globe,
  Monitor,
  ShieldCheck,
  Volume2,
  FolderOpen,
  ExternalLink,
} from 'lucide-react';
import PageHeader from '@/components/PageHeader/PageHeader';
import styles from './page.module.css';

const V26_RELEASE_URL =
  'https://github.com/ShadowWalkerNC/BibleDesk/releases/download/v1.0.0-beta.26/BibleDesk-v26-Windows-x64-Portable.zip';
const V26_ZIP_SHA256 =
  '166C13B0A55B99337EA1970E8312828E819572C58E3DE6344E504664D5ACAD27';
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
          subtitle="Current public Windows x64 portable beta (v26). Stable V1 is not yet released."
        />

        <p className={styles.disclaimer}>
          BibleDesk is source-only reference and education — no account is
          required for reading or personal notes, study tools retrieve source material rather than interpret Scripture, and unverified texts remain excluded until
          rights are validated.
        </p>

        {/* 1. Windows Beta Portable & Safe CMD Setup */}
        <section className={`${styles.card} glass-card`}>
          <div className={styles.sectionHeader}>
            <Monitor size={22} className={styles.sectionIcon} />
            <div>
              <h2 className={styles.sectionTitle}>
                Windows Desktop Beta (v1.0.0-beta.26 · x64)
              </h2>
              <span className={styles.sectionTag}>
                Supported: Windows 10 / 11 (64-bit) · Offline-First · 82.9 MiB ZIP
              </span>
            </div>
          </div>
          <p className={styles.sectionDesc}>
            Bundles two verified public-domain editions (<strong>ASV</strong>{' '}
            and <strong>WEB</strong>) plus STEP TAHOT/TAGNT source rows, STEP
            brief lexicon, OpenBible cross-references, STEP TIPNR People &amp;
            Places, and Easton&rsquo;s 1897 Dictionary. Extract the ZIP and run{' '}
            <code>SETUP-BIBLEDESK.cmd</code> to verify checksums, choose or
            create your Library folder, copy all third-party/license notices,
            and launch offline guest reading.
          </p>

          <p>
            <a href={V26_RELEASE_URL} className={styles.outlineLink}>
              <Download size={14} />
              <span>Download BibleDesk-v26-Windows-x64-Portable.zip</span>
            </a>
          </p>

          <ol className={styles.steps}>
            <li>
              <FolderOpen size={14} />{' '}
              <strong>First-run setup &amp; library path:</strong> run{' '}
              <code>SETUP-BIBLEDESK.cmd</code> to choose and validate your
              Library folder (default{' '}
              <code>%USERPROFILE%\Documents\BibleDesk-Library</code>). Existing{' '}
              <code>reading.state</code> and note files are preserved
              automatically; write checks use a unique non-overwriting temp
              probe.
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
              <strong>Verify SHA-256 checksums:</strong>
            </li>
          </ol>

          <pre className={styles.codeBlock}>
            <code>{`BibleDesk-v26-Windows-x64-Portable.zip (86,894,038 bytes)
SHA-256: ${V26_ZIP_SHA256}

BibleDesk.exe (130,431,488 bytes)
SHA-256: ${V26_DESKTOP_SHA256}

ChurchService\\bibledesk-church-server.exe (optional loopback review)
SHA-256: ${V26_SERVER_SHA256}

bibledesk-review-launcher.exe (31,749,632 bytes)
SHA-256: ${V26_LAUNCHER_SHA256}`}</code>
          </pre>

          <p className={styles.hint}>
            Uninstall cleanly with{' '}
            <code>SETUP-BIBLEDESK.cmd /UNINSTALL /INSTALLDIR &quot;path&quot;</code>
            . Uninstall refuses unsafe roots or directories without the
            BibleDesk install manifest, deletes only manifest-recorded files,
            and preserves your Library notes and highlights.
          </p>
        </section>

        {/* 2. Web Reader */}
        <section className={`${styles.card} glass-card`}>
          <div className={styles.sectionHeader}>
            <Globe size={22} className={styles.sectionIcon} />
            <div>
              <h2 className={styles.sectionTitle}>Web Reader (PWA)</h2>
              <span className={styles.sectionTag}>
                Cross-platform browser · Browser-local speech option
              </span>
            </div>
          </div>
          <p className={styles.sectionDesc}>
            Use the responsive web reader directly in Chrome, Edge, Safari, or
            Firefox. Web read-aloud uses your browser&rsquo;s built-in local
            speech synthesis when supported (separate from the desktop
            app&rsquo;s local Kokoro ONNX engine).
          </p>
          <p className={styles.sectionDesc}>
            You can read as a guest. The beta.27 Windows installer and optional desktop account connection are still in review; the installer is not available here. The public v26 ZIP does not sync with your web account.
          </p>
          <Link href="/feedback" className={styles.outlineLink}>Help / Feedback</Link>
          <Link href="/bible" className={styles.outlineLink}>
            <span>Open the web reader</span>
            <BookOpen size={13} />
          </Link>
        </section>

        {/* 3. Honestly Unreleased Platforms */}
        <section className={`${styles.card} glass-card`}>
          <h2 className={styles.sectionTitle}>Planned platforms and updates</h2>
          <p className={styles.sectionDesc}>
            macOS and Linux native installers, signed Android/iOS app-store
            builds, physical TV hardware builds, and public/LAN multi-site
            church hosting are not shipped in V1 beta. Linux and macOS are planned in V1.3; Church service expansion in V2; mobile and TV in V3. Check for Updates and stable/beta channels are planned, not yet released.
          </p>
        </section>

        <Link href="/#roadmap" className={styles.outlineLink}>View the V1–V5 roadmap</Link>
        <Link
          href="https://github.com/ShadowWalkerNC/BibleDesk/releases/tag/v1.0.0-beta.26"
          className={styles.outlineLink}
        >
          <span>View v1.0.0-beta.26 release notes on GitHub</span>
          <ExternalLink size={12} />
        </Link>
      </div>
    </main>
  );
}
