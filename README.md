# BibleDesk

BibleDesk is a free, open-source, local-first Scripture study application. Read the Bible, follow source-backed references and keep personal notes on your own device. Offline Windows reading requires no account or provider key. BibleDesk excludes AI features.

**[Official website](https://bibledesk.up.railway.app/) · [Download for Windows](https://bibledesk.up.railway.app/download) · [Version roadmap](https://bibledesk.up.railway.app/#roadmap) · [Feedback](https://bibledesk.up.railway.app/feedback)**

[Release roadmap and feature matrix](ROADMAP.md) · [Privacy](https://bibledesk.up.railway.app/privacy) · [Terms and sources](https://bibledesk.up.railway.app/terms) · [Telemetry and feedback](https://bibledesk.up.railway.app/telemetry)

## Reading and support

[Open the guest reader](https://bibledesk.up.railway.app/bible) without signing in. The hosted reader and Windows app have different edition lists. A web account does not sync your Windows library.

[GitHub releases](https://github.com/ShadowWalkerNC/BibleDesk/releases) lists published downloads. [GitHub issues](https://github.com/ShadowWalkerNC/BibleDesk/issues) are public. Use fictional examples and leave out personal details. On the [feedback page](https://bibledesk.up.railway.app/feedback), you can add just the website version and a compact or wide window label to a draft. Both are off by default. Review the draft and send it from your email app. Permission to prepare a redacted issue is a separate choice.

Use [study export](https://bibledesk.up.railway.app/system) on a private browser profile. Choose browser-only data or explicitly include signed-in notes and collections. Protect the unencrypted file. Browser maintenance and overwrite restore are disabled. Keep any earlier backups.

## Web study tools

In the web reader, open Study. Search shows matching verses in the selected edition. A Strong’s number opens the Connected dictionary. Enter a Strong’s number such as H2617 to look up a dictionary entry and follow numbered links in its derivation. These lookups are independent of the words in your translation. Use Cross-Refs to visit a linked verse and return to the previous passage.

## Windows 1.0.1 · U.S. edition

[Native reader and installer recipe](windows/1.0.1/README.md) · [Exact source commit](https://github.com/ShadowWalkerNC/BibleDesk/tree/a3f605b489ed5f07b8905cffa14196252347fdc6) · [Verification record](docs/windows-1.0.1.json)

[Download Setup for Windows x64](https://github.com/ShadowWalkerNC/BibleDesk/releases/download/v1.0.1/BibleDesk-1.0.1-Windows-x64-Setup.exe) · [Release notes](https://github.com/ShadowWalkerNC/BibleDesk/releases/tag/v1.0.1)

The installer and app are unsigned. Windows may show an unknown publisher. The U.S. edition is publicly accessible on GitHub without a location check. The source includes the unchanged 66-book WEB Classic starter. The installer offers ASV, Darby, Young’s Literal and Berean Standard Bible Third Printing as optional files. Those four files are absent from the source archive. KJV is excluded. See the [edition notices](windows/1.0.1/notices/TEXT-SOURCES.txt).

**Using the beta.26 portable preview?** Setup does not upgrade beta.26 in place. Keep your app, make a private backup of the whole library, and do not reuse the old folders for a new install. Do not uninstall to bypass an upgrade check. See the [supported upgrade instructions](https://github.com/ShadowWalkerNC/BibleDesk/releases/tag/v1.0.1).

Before running Setup, verify `BibleDesk-1.0.1-Windows-x64-Setup.exe` (46,944,868 bytes) using `Get-FileHash -Algorithm SHA256`. The expected digest is `267bc00e6c326c240670c1ac328adcde60b8e64f21c89426813d46aeecc3ef3e`. Stop on a mismatch. A hash does not authenticate an unsigned publisher. Back up the entire library before upgrading. Follow the [Windows instructions](windows/1.0.1/notices/README.md). Automatic updates are disabled.

### Read, verify and update

![BibleDesk 1.0.1 reading Genesis 1 in WEB Classic](public/screenshots/1.0.1/reader.jpg)

- If the optional texts are unavailable, choose **Edition → Verify installed editions**, close the panel and reopen Edition. [See the five-edition menu](public/screenshots/1.0.1/editions.jpg).
- Use **Help → Software updates → Check for updates** to check stable release information on GitHub. GitHub sees the network address. The comparison is local. No installer is downloaded or executed. [Update window](public/screenshots/1.0.1/updates.jpg).
- **F1 → Performance telemetry and privacy** offers two session counters, off by default. Disabling measurement or quitting clears the counters. A snapshot, version and platform, and redacted issue permission are separate choices. Only you can send a support email. [Feedback](public/screenshots/1.0.1/feedback.jpg) · [Measurement settings](public/screenshots/1.0.1/telemetry.jpg).
- The recorded RC1 upgrade preserved the registered path, both shortcuts and eight library files before launch. The wizard also checks specific 1.0.0 and beta.27 predecessors. These paths were not exercised in that run. The [previous 1.0.0 record](docs/windows-1.0.0.json) remains available.

## Earlier Windows preview • v1.0.0-beta.26

The [Windows preview](https://bibledesk.up.railway.app/download) runs on Windows 10 and 11 x64. GitHub lists this portable ZIP as a prerelease. It includes a setup helper. Use the installer above for 1.0.1.

1. Download `BibleDesk-v26-Windows-x64-Portable.zip` under [release tag v1.0.0-beta.26](https://github.com/ShadowWalkerNC/BibleDesk/releases/tag/v1.0.0-beta.26). Check the file size (86,894,038 bytes) and SHA-256 before extracting it.
   `166C13B0A55B99337EA1970E8312828E819572C58E3DE6344E504664D5ACAD27`.
2. Extract the ZIP and run `SETUP-BIBLEDESK.cmd`. Choose a library folder for your reading position, notes and bookmarks.
3. Read the bundled American Standard Version (ASV) and World English Bible (WEB) offline. Explore word-study source rows, cross-references, people and places, and reference resources. A contextual word-study match is not proof of exact translation alignment.

Keep a separate backup of your library before changing or upgrading software. Local data is accessible to people with access to your device or its backups.

The [preview record](docs/windows-preview.json) identifies only this older ZIP. The version reported by the website health endpoint belongs to the web service. Check the release tag above when reporting a desktop issue.

## One product, one roadmap

The native Rust desktop reader is the foundation. The public website is the download, roadmap and community resource hub. A new Rust-backed online reader and optional connected services are in private development, planned behind the same public website domain with guest reading and optional sign-in; the existing Next.js reader and backend are transitional. They are not the new Rust service. The current Windows download does not sync libraries with a web account. Retired assistant and legacy integration routes are not supported product features.

| Milestone | Status and direction |
| --- | --- |
| V1 – Scripture study foundation | Windows 1.0.1 x64 U.S. installer available. Automatic updates remain disabled. |
| V2 – Churches and libraries | Private tests cover local connections and separation between church workspaces. Optional sync, church-owned or hosted services, tenant privacy, invitations, roles and shared resources are not released. |
| V3 – Mobile and displays | A Rust-backed mobile browser reader is in private testing. Android phone work follows desktop and server acceptance. iPhone and TV are deferred. |
| V4 – Deeper learning | A private prototype links study references to their source edition. Study guides, worksheets, devotional resources and print acceptance remain in validation. |
| V5 – Operations and community | Feedback drafts and a private recovery rehearsal are available for review. Installed updates, production recovery, monitoring and support readiness remain to be validated. |

The roadmap describes development work without assigning release dates. Sermon workflows are deferred.

## Contribute

This checkout contains the transitional website and web backend, with archived platform experiments and a TypeScript SDK. The exact Windows source snapshot is under `windows/1.0.1/`. Its nested planning files describe earlier milestones. Use the top-level release record for distribution status. Do not treat the archived Electron, Android or extension shells as current supported releases.

For local website development, use Node.js 24 and the locked dependencies. Use a disposable checkout with no production credentials or data.

```sh
npm ci
npm run dev -- --hostname 127.0.0.1
npm run typecheck
```

Open `http://127.0.0.1:3000`. Run `node scripts/verify-windows-preview.mjs` to compare the installer and preview records with the website source and this README offline. Existing architecture, deployment and operations documents describe historical web infrastructure and may not reflect the current Rust roadmap. Do not use old assistant/provider instructions as current capabilities, or connect development instances to production data.

Use the [developer resources](https://bibledesk.up.railway.app/developers) and [feedback page](https://bibledesk.up.railway.app/feedback). Feedback is a reviewed local email draft; nothing is automatically sent or posted to GitHub. Include the version, platform and steps to reproduce, using fictional examples. Leave out names, prayer requests, private notes and credentials.

## License and source rights

BibleDesk code is [MIT licensed](LICENSE). Scripture editions, maps, lexicons and other resources have separate terms. Keep bundled credits and notices with the files. Review [ASV](https://ebible.org/eng-asv/copyright.htm) and [WEB](https://ebible.org/eng-web/copyright.htm) publisher notices, exact edition provenance and applicable territory before redistribution. The World English Bible name is reserved for unchanged text. Exact edition matching of some historical converted files remains open. KJV is withheld pending digital-source and applicable [UK rights](https://assets.cambridge.org/97805211/63347/copyright/9780521163347_copyright_info.pdf) review.

The open-source code license does not grant rights to third-party content. Additional editions are admitted only with verified source and permission.
