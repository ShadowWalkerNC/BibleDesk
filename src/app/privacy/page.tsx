import styles from '../feedback/page.module.css';

export default function PrivacyPage() {
  return (
    <article className={styles.page}>
      <h1>Privacy at BibleDesk</h1>
      <p>Read Scripture as a guest. Windows and the website use separate storage. Signing in on the website does not connect your desktop library.</p>
      <h2>On your device</h2>
      <p>Windows stores your library on this computer. The web reader can use browser storage for preferences, notes, highlights and sign-in state. Other people with access to your device, browser profile, backups or exported files may be able to read them. Browser storage can be lost when site data is cleared.</p>
      <p>Keep backups private. Avoid names, locations and identifying details about vulnerable people, including in prayers. An approximate region or pseudonym can still identify someone.</p>
      <h2>Windows performance and updates</h2>
      <p>Optional performance measurement starts off. When enabled, it counts interface updates and those taking over 50 milliseconds in memory for this session. Turn it off or exit to clear the counters. A separate choice includes a snapshot in an F1 draft. Review the draft before copying or opening email. Clearing the app cannot erase copies already in another app.</p>
      <p>Help → Software updates → Check for updates contacts GitHub for stable release information. GitHub sees the network address. The check compares versions locally without sending your installed version, library or account details. It does not install software.</p>
      <h2>Online requests</h2>
      <p>Website requests reach BibleDesk and its hosting provider, Railway. Requests can include your IP address, browser information, passage references and search terms. Operational logs may record request details. Account features can store information you supply on the server. GitHub handles release downloads and public issues.</p>
      <h2>Feedback and choices</h2>
      <p>Automatic product telemetry is off. <a href="/telemetry">Optional support details</a> appear in a draft for review. Copying places the draft on your clipboard. Opening an email draft passes it to your email app. Sending identifies your email address to the recipient. Do not include journal contents, passwords or private records.</p>
      <p>For privacy questions or account data requests, use <a href="/feedback">private feedback</a>. Do not post personal information on GitHub.</p>
      <a href="/terms">Terms and sources</a>
    </article>
  );
}
