import Link from 'next/link';
import {
  ArrowDown, ArrowRight, BookOpen, CheckCircle2, Clock, Code2, Download,
  ExternalLink, Globe, MessageSquare, Monitor, ShieldCheck, Users, Volume2,
} from 'lucide-react';
import styles from './MarketingShowcase.module.css';

import { INSTALLER_STATUS, WINDOWS_VERSION } from '@/lib/windows-release';

export { V26_RELEASE_URL, V26_ZIP_SHA256, V26_EXE_SHA256, V26_SERVER_SHA256 } from '@/lib/windows-release';

const milestones = [
  {
    id: 'V1', title: 'Scripture study foundation', status: 'Baseline available',
    items: [
      'The public Windows beta.26 preview includes offline reading, local notes, search and study tools.',
      'The public Windows beta.26 preview is available as the portable ZIP with its setup helper. The one-click installer is in final private validation; physical install, upgrade, removal and recovery must pass before it becomes the primary download.',
      'We plan accessibility and study tool improvements for V1.1, a shared Rust server with optional sync for V1.2, and Mac and Linux packages for V1.3.',
      'Planned signed updates with stable and beta channels and the choice to defer.',
    ],
  },
  {
    id: 'V2', title: 'Churches and libraries', status: 'Private prototype',
    items: ['Private loopback sync and fictional church tests have passed. Desktop integration and real hosted service are not released.', 'Church-owned or hosted server with separate data, invitations and roles.', 'Groups, pastor-published resources, sermon scheduling, private or consent-based prayer, approved casting.', 'V2.1 additional editions only with verified source and permissions.'],
  },
  {
    id: 'V3', title: 'Mobile and displays', status: 'Private browser prototype',
    items: ['A private Rust-backed browser reader has passed fictional-data and responsive checks; it is not an app-store release.', 'Android development is deferred; iOS and TV remain future platforms.', 'Test the shared reader on touchscreens and televisions, including navigation by remote control.'],
  },
  {
    id: 'V4', title: 'Deeper learning', status: 'Private prototype',
    items: ['Private source-linked worksheets and reference checks have passed with fictional data. Print and production acceptance remain in validation.', 'Guided study, devotionals, worksheets, pronunciation and original-language reference resources.', 'Evidence-linked concordance, maps and historical sources, with citations and uncertainty visible.'],
  },
  {
    id: 'V5', title: 'Operations and community', status: 'Private rehearsal',
    items: ['A private offline source recovery drill passed; installed-app updates and production recovery are still unverified.', 'Reproducible builds, signed updates, backup and recovery, monitoring and support.', 'Privacy-preserving feedback, contributor tools and approved project community integrations.'],
  },
] as const;

export default function MarketingShowcase() {
  return (
    <>
      <section className={styles.hero}>
        <div className={styles.heroInner}>
          <div className={styles.heroCopy}>
            <p className={styles.eyebrow}><span className={styles.liveDot} /> Windows · {WINDOWS_VERSION}</p>
            <h1>Read the Word.<br /><em>Explore its context.</em></h1>
            <p className={styles.lead}>Read the Bible for free, even offline. Follow cross-references, explore the original languages and keep your notes beside the passage.</p>
            <div className={styles.actions}>
              <Link href="/download" className={styles.primary}><Download size={18} /> Download for Windows <ArrowRight size={17} /></Link>
              <a href="#experience" className={styles.secondary}>See BibleDesk <ArrowDown size={16} /></a>
            </div>
            <p className={styles.fine}>Windows 10/11 x64 · 82.9 MiB portable ZIP · ASV and WEB included. No account needed for offline reading.</p>
            <Link href="/download" className={styles.textLink}>Setup guide and checksums <ArrowRight size={14} /></Link>
          </div>
          <figure className={styles.heroFigure}>
            <div className={styles.frameLabel}><span><Monitor size={15} /> BibleDesk desktop</span><span>beta.26 preview</span></div>
            <img src="/screenshots/01_v26_1280x720_slim_rail.png" alt="Actual BibleDesk beta.26 Windows preview, showing Genesis chapter one on a cream reading canvas with a compact blue navigation rail" className={styles.heroImage} width={1254} height={694} />
            <figcaption>Genesis 1 · American Standard Version</figcaption>
          </figure>
        </div>
      </section>

      <div className={styles.trustBar}>
        <div className={styles.trustInner}>
          <span><ShieldCheck size={18} /> Notes on your device</span>
          <span><BookOpen size={18} /> Reference tools</span>
          <span><Globe size={18} /> Offline Windows reading</span>
          <span><Volume2 size={18} /> Optional local narration</span>
        </div>
      </div>

      <section className={styles.section} id="experience">
        <div className={styles.sectionHeader}>
          <p className={styles.eyebrowLight}>The experience</p>
          <h2 id="shots-heading">Scripture stays at the center.</h2>
          <p>Open study tools when you need them, then return to the text. These screenshots show the current beta.26 Windows preview.</p>
        </div>
        <div className={styles.gallery}>
          <figure className={styles.featureShot}>
            <img src="/screenshots/05_v26_1280x720_right_study_guide.png" alt="Actual Windows BibleDesk beta.26 preview with Scripture on the left and its study guide drawer open on the right" width={1258} height={707} loading="lazy" />
            <figcaption><strong>Study without losing your place</strong><span>beta.26 · Windows · reference tools beside Scripture.</span></figcaption>
          </figure>
          <figure className={styles.featureShot}>
            <img src="/screenshots/06_v26_1280x720_kokoro_read_aloud.png" alt="Actual BibleDesk beta.26 Windows local Kokoro narration controls" width={1258} height={707} loading="lazy" />
            <figcaption><strong>Listen when you choose</strong><span>beta.26 · Windows · narration requires separate local Kokoro files.</span></figcaption>
          </figure>
          <figure className={styles.featureShot}>
            <img src="/screenshots/02_v26_wide_slim_rail.png" alt="Actual BibleDesk v26 wide Windows desktop view with File, View, Study and Preferences menus" loading="lazy" />
            <figcaption><strong>Flexible desktop navigation</strong><span>beta.26 · Windows · expanded desktop menu and compact navigation rail.</span></figcaption>
          </figure>
        </div>
      </section>

      <section className={styles.audienceSection} id="audiences">
        <div className={styles.sectionInner}>
          <div className={styles.sectionHeader}>
            <p className={styles.eyebrowLight}>One study space, different paths</p>
            <h2>For readers, churches and developers.</h2>
          </div>
          <div className={styles.cards}>
            <article id="readers" className={styles.card}>
              <BookOpen size={26} /><h3>Individual readers</h3>
              <p>Compare ASV and WEB, look up words and save your observations. Keep a backup of your local library, especially before changing computers.</p>
              <Link href="/download" className={styles.textLink}>Get the Windows preview <ArrowRight size={15} /></Link>
            </article>
            <article id="churches" className={styles.card}>
              <Users size={26} /><h3>Churches and groups</h3>
              <p>The Windows preview lets you preview Church on one computer. Use fictional examples. Shared study spaces with invitations and roles are planned for V2.</p>
              <a href="#roadmap" className={styles.textLink}>Explore the Church roadmap <ArrowRight size={15} /></a>
            </article>
            <article id="developers" className={styles.card}>
              <Code2 size={26} /><h3>Developers</h3>
              <p>Help build a shared, reusable Rust Scripture core and versioned server. Review source provenance, contribute accessibility fixes and reproduce verified packages.</p>
              <Link href="/developers" className={styles.textLink}>Developer resources <ArrowRight size={15} /></Link>
            </article>
          </div>
        </div>
      </section>

      <section className={styles.section} id="roadmap">
        <div className={styles.roadmapIntro}>
          <div className={styles.sectionHeader}>
            <p className={styles.eyebrowLight}>Version roadmap</p>
            <h2 id="roadmap-heading">From V1 to V5.</h2>
            <p>The beta.26 Windows preview is available now. Private validation and prototype milestones are not public releases. Physical acceptance and production readiness remain separate gates; release dates are open.</p>
          </div>
          <aside id="matrix-heading" className={styles.releaseCard} aria-label="Current release status">
            <div className={styles.releaseBadge}><CheckCircle2 size={16} /> Windows preview available</div>
            <h3>{WINDOWS_VERSION}</h3>
            <p>Windows x64 portable ZIP. {INSTALLER_STATUS}</p>
            <Link href="/download" className={styles.textLink}>Download and technical details <ArrowRight size={14} /></Link>
          </aside>
        </div>
        <ol className={styles.timeline}>
          {milestones.map((m, i) => (
            <li key={m.id} className={styles.milestone}>
              <div className={styles.versionMark}>{m.id}</div>
              <article className={styles.milestoneCard}>
                <div className={styles.milestoneHead}><h3>{m.title}</h3><span className={i === 0 ? styles.current : styles.planned}><Clock size={14} />{m.status}</span></div>
                <ul>{m.items.map((item) => <li key={item}>{item}</li>)}</ul>
              </article>
            </li>
          ))}
        </ol>
      </section>

      <section className={styles.online} aria-labelledby="online-heading">
        <div className={styles.onlineInner}>
          <div><p className={styles.eyebrow}>Web reader</p><h2 id="online-heading">Read in your browser.</h2>
          <p>Open a passage, search a translation or follow cross-references without signing in. The web reader has its own edition list. The new Rust service is still in development.</p><Link href="/bible" className={styles.primary}>Open web reader <ArrowRight size={17} /></Link></div>
          <div className={styles.previewBox}><Globe size={28} /><h3>Your library today</h3><p>The Windows preview keeps your notes on this computer. It does not sync them with a web account. Back up your library somewhere only you can access.</p><span className={styles.planned}><Clock size={15} /> Desktop sync unavailable</span></div>
        </div>
      </section>

      <section className={styles.section} id="community">
        <div className={styles.sectionHeader}><p className={styles.eyebrowLight}>Build with us</p><h2>Community and feedback.</h2><p>Make BibleDesk better through verified reports, accessible study tools and careful source contributions.</p></div>
        <div className={styles.cards}>
          <article className={styles.card}><Users size={25} /><h3>Community reports</h3><p>Check GitHub for known issues before reporting a problem. Posts there are public. Keep personal details out of reports.</p><a href="https://github.com/ShadowWalkerNC/BibleDesk/issues" className={styles.textLink}>Browse public issues <ExternalLink size={14} /></a></article>
          <article className={styles.card}><Code2 size={25} /><h3>Contribute</h3><p>Browse source, releases and contribution resources. Follow the edition and rights review process.</p><a href="https://github.com/ShadowWalkerNC/BibleDesk" className={styles.textLink}>View GitHub repository <ExternalLink size={14} /></a></article>
          <article className={styles.card}><MessageSquare size={25} /><h3>Share feedback</h3><p>Tell us what happened using fictional examples. Leave out names and private notes. Review the email draft before sending.</p><Link href="/feedback" className={styles.textLink}>Help / Feedback <ArrowRight size={15} /></Link></article>
        </div>
      </section>

      <footer className={styles.footer}>
        <div className={styles.footerInner}><div><strong>BibleDesk</strong><p>Scripture study. Local first. Source-backed.</p></div>
          <nav aria-label="Footer navigation"><Link href="/download">Downloads</Link><a href="#roadmap">Roadmap</a><Link href="/developers">Developers</Link><Link href="/feedback">Feedback</Link><a href="https://github.com/ShadowWalkerNC/BibleDesk/releases">GitHub releases</a></nav>
        </div>
        <div className={styles.footerBottom}>BibleDesk for Windows · {WINDOWS_VERSION} · Free to read offline<br />Hosted web/API · <a href="/api/health">service health and version</a></div>
      </footer>
    </>
  );
}
