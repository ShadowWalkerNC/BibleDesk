import WINDOWS_SOURCE from '../../../docs/windows-1.0.1.json';
import Link from 'next/link';
import { TRANSLATIONS } from '@/types';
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

import {
  WINDOWS_VERSION, WINDOWS_ARTIFACT_TAG, WINDOWS_NOTES,
  V26_RELEASE_URL, V26_ZIP_SHA256, V26_EXE_SHA256, V26_SERVER_SHA256,
  V26_LAUNCHER_SHA256,
} from '@/lib/windows-release';

export default function DownloadPage() {
  return (
    <div className={styles.main}>
      <div className="container">
        <PageHeader
          icon={BookOpen}
          title="Download BibleDesk for Windows"
          subtitle="Windows 10 and 11 (64-bit) · U.S. edition"
        />

        <section className={`${styles.card} glass-card`} aria-labelledby="setup-heading">
          <div className={styles.sectionHeader}>
            <Monitor size={22} className={styles.sectionIcon} />
            <h2 className={styles.sectionTitle} id="setup-heading">BibleDesk {WINDOWS_SOURCE.version} for Windows</h2>
          </div>
          <p className={styles.sectionDesc}>
            Read offline without an account. Setup includes World English Bible Classic (66 books).
            Choose ASV 1901, Darby, Young’s Literal or Berean Standard Bible (Third Printing) during installation.
          </p>
          <p className={styles.disclaimer}>
            <strong>Unsigned installer and app.</strong> Windows may show an unknown publisher.
            Check the file before running it. A matching hash verifies the file against this record, not the publisher’s identity.
          </p>
          <p className={styles.sectionDesc}>
            <strong>Using the beta.26 portable preview?</strong> Setup cannot upgrade that version in place.
            Keep your existing app, back up the whole library and do not reuse either folder for a new installation.
            {' '}<Link href="/feedback">Ask for help before moving your library</Link>.
          </p>
          <p>
            <a href={WINDOWS_SOURCE.download} className={styles.outlineLink}>
              <Download size={14} aria-hidden="true" /> Download Setup.exe ({(WINDOWS_SOURCE.bytes / 1048576).toFixed(1)} MiB)
            </a>
          </p>
          <ol className={styles.steps}>
            <li><ShieldCheck size={14} aria-hidden="true" /><span>In PowerShell, run this command in the download folder. Stop if the SHA-256 differs.</span></li>
          </ol>
          <pre className={styles.codeBlock}><code>{`Get-FileHash -Algorithm SHA256 .\\${WINDOWS_SOURCE.filename}
${WINDOWS_SOURCE.bytes.toLocaleString('en-US')} bytes
SHA-256: ${WINDOWS_SOURCE.sha256}`}</code></pre>
          <p className={styles.sectionDesc}>
            Close BibleDesk and back up your entire library. Run Setup under your usual Windows account.
            For a new installation, choose separate app and library folders. For a recognized 1.0.0, RC1 or beta.27 upgrade, keep the registered library.
            If Setup cannot verify the old installation, stop and keep your files.
          </p>
          <p className={styles.hint}>
            Missing an edition? Choose <strong>Edition → Verify installed editions</strong>, close the panel and reopen Edition.
            You may see older review wording during verification.
          </p>
          <p className={styles.hint}>
            Use <strong>Help → Software updates → Check for updates</strong> to compare versions on GitHub.
            Setup is never downloaded or launched by the check. Press F1 for a feedback draft.
            Performance counters are optional, local and off by default.
          </p>
          <p className={styles.hint}>
            <Link href="/privacy">Privacy</Link> · <Link href="/terms">Terms and sources</Link> · <Link href="/telemetry">Telemetry choices</Link>
          </p>
          <a href={WINDOWS_SOURCE.notes} className={styles.outlineLink}>Release notes and source <ExternalLink size={15} /></a>
        </section>

        <details className={`${styles.card} glass-card`}>
          <summary>Earlier portable preview · beta.26 ZIP and checksums</summary>
          <div className={styles.sectionHeader}>
            <Monitor size={22} className={styles.sectionIcon} />
            <div>
              <h2 className={styles.sectionTitle}>
                {WINDOWS_VERSION} — Windows desktop
              </h2>
              <span className={styles.sectionTag}>
                Windows 10 / 11 (64-bit) · 82.9 MiB portable ZIP
              </span>
            </div>
          </div>
          <p className={styles.sectionDesc}>
            Includes the American Standard Version (<strong>ASV</strong>){' '}
            and World English Bible (<strong>WEB</strong>) plus STEP TAHOT/TAGNT source rows, STEP
            brief lexicon, OpenBible cross-references, STEP TIPNR People &amp;
            Places, and Easton&rsquo;s 1897 Dictionary.
          </p>

          <p>
            <a href={V26_RELEASE_URL} className={styles.outlineLink}>
              <Download size={14} />
              <span>Download beta.26 portable ZIP</span>
            </a>
          </p>

          <ol className={styles.steps}>
            <li>
              <ShieldCheck size={14} />{' '}
              <strong>Check the ZIP.</strong> Compare its SHA-256 with the first value below.
              If the values differ, stop and report the mismatch.
            </li>
            <li>
              <FolderOpen size={14} />{' '}
              <strong>Choose your library.</strong> Extract the ZIP and run <code>SETUP-BIBLEDESK.cmd</code> and select a
              folder for your library. The default is <code>%USERPROFILE%\Documents\BibleDesk-Library</code>.
              Back up your existing folder before changing versions.
            </li>
            <li>
              <Volume2 size={14} />{' '}
              <strong>Optional narration.</strong> Kokoro requires separate local model and runtime files
              in <code>models\kokoro</code>. You can read without them.
            </li>
          </ol>

          <h3 className={styles.sectionTitle}>Technical package details and SHA-256 checksums</h3>
          <p className={styles.hint}>The older Windows preview uses the immutable package and release tag <code>{WINDOWS_ARTIFACT_TAG}</code>. Its checksums apply only to this preview.</p>
          <pre className={styles.codeBlock}>
            <code>{`BibleDesk-v26-Windows-x64-Portable.zip (86,894,038 bytes)
SHA-256: ${V26_ZIP_SHA256}

BibleDesk.exe (130,431,488 bytes)
SHA-256: ${V26_EXE_SHA256}

ChurchService\\bibledesk-church-server.exe (optional loopback review)
SHA-256: ${V26_SERVER_SHA256}

bibledesk-review-launcher.exe (31,749,632 bytes)
SHA-256: ${V26_LAUNCHER_SHA256}`}</code>
          </pre>

          <p className={styles.hint}>
            Before removing the app, back up your library and confirm the installation folder.
            If you used the setup script, replace &quot;path&quot; with that installation folder in
            {' '}<code>SETUP-BIBLEDESK.cmd /UNINSTALL /INSTALLDIR &quot;path&quot;</code>. Keep your library separate.
          </p>
          <a href={WINDOWS_NOTES} className={styles.outlineLink}>Preview release notes</a>
        </details>

        <section className={`${styles.card} glass-card`}>
          <div className={styles.sectionHeader}>
            <Globe size={22} className={styles.sectionIcon} />
            <h2 className={styles.sectionTitle}>Online reading and sync</h2>
          </div>
          <p className={styles.sectionDesc}>
            <Link href="/bible">Open the web reader</Link> without an account. Read online in{' '}
            {TRANSLATIONS.map(t => t.name).join(', ')}. Search counts matching verses in one edition.
            Strong’s numbers open dictionary entries. The web reader has no verified word-by-word links.
          </p>
          <p className={styles.sectionDesc}>
            Use Setup to select offline editions.
            Separate edition packs are unavailable for public download.
            Your Windows library does not sync with the web reader. Keep a private backup before moving computers.
          </p>
          <Link href="/feedback" className={styles.outlineLink}>Help / Feedback</Link>
        </section>

        <section className={`${styles.card} glass-card`}>
          <h2 className={styles.sectionTitle}>Planned platforms and updates</h2>
          <p className={styles.sectionDesc}>
            Plans include Mac, Linux, shared church spaces and Android.

            We also plan signed updates with a choice of stable or beta releases.
          </p>
        </section>

        <Link href="/#roadmap" className={styles.outlineLink}>View the V1–V5 roadmap</Link>
      </div>
    </div>
  );
}
