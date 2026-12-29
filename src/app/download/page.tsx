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

import {
  WINDOWS_VERSION, WINDOWS_ARTIFACT_TAG, WINDOWS_NOTES, INSTALLER_STATUS,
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
          subtitle="Version 1 baseline available for Windows 10 and 11 (64-bit)."
        />

        <p className={styles.disclaimer}>
          {INSTALLER_STATUS} Until the installer passes final acceptance, use the available Version 1 portable ZIP with its setup helper. You can read and take notes offline
          without an account. The Version 1 Windows baseline does not sync your library with the web.
        </p>

        {/* 1. Windows Beta Portable & Safe CMD Setup */}
        <section className={`${styles.card} glass-card`}>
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
              <span>Download Version 1 portable ZIP</span>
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
          <p className={styles.hint}>The current Version 1 baseline uses the existing package and release tag <code>{WINDOWS_ARTIFACT_TAG}</code> for backward compatibility. The file and checksums have not changed.</p>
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
        </section>

        <section className={`${styles.card} glass-card`}>
          <div className={styles.sectionHeader}>
            <Globe size={22} className={styles.sectionIcon} />
            <h2 className={styles.sectionTitle}>Online reading and sync</h2>
          </div>
          <p className={styles.sectionDesc}>
            A new Rust-backed browser reader is in private testing and is planned behind this same website domain. Guest reading and optional sign-in are planned; the existing Next.js reader is transitional. Optional sync and the new online experience are not part of the current Windows download.
            Your Windows notes stay on your device. Keep a private backup before moving to another computer.
          </p>
          <Link href="/feedback" className={styles.outlineLink}>Help / Feedback</Link>
        </section>

        <section className={`${styles.card} glass-card`}>
          <h2 className={styles.sectionTitle}>Planned platforms and updates</h2>
          <p className={styles.sectionDesc}>
            We plan Mac and Linux packages in V1.3, shared church spaces in V2 and mobile and TV apps in V3.
            The Windows Church preview runs on one computer. Use fictional examples only.
            We also plan signed updates with a choice of stable or beta releases.
          </p>
        </section>

        <Link href="/#roadmap" className={styles.outlineLink}>View the V1–V5 roadmap</Link>
        <Link
          href={WINDOWS_NOTES}
          className={styles.outlineLink}
        >
          <span>Technical release notes ({WINDOWS_ARTIFACT_TAG})</span>
          <ExternalLink size={12} />
        </Link>
      </div>
    </div>
  );
}
