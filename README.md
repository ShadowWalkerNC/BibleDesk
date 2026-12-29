# BibleDesk

BibleDesk is a free, open-source, local-first Scripture study application. Read the Bible, follow source-backed references and keep personal notes on your own device. No account, AI assistant or provider key is required for offline Windows reading.

**[Official website](https://bibledesk.up.railway.app/) · [Download for Windows](https://bibledesk.up.railway.app/download) · [Version roadmap](https://bibledesk.up.railway.app/#roadmap) · [Feedback](https://bibledesk.up.railway.app/feedback)**

## Version 1 — Windows baseline

**Version 1** is available now for Windows 10/11 x64 as a portable ZIP with its setup helper.

1. Download Version 1 from the official download page. For compatibility the existing technical package is `BibleDesk-v26-Windows-x64-Portable.zip` under [release tag v1.0.0-beta.26](https://github.com/ShadowWalkerNC/BibleDesk/releases/tag/v1.0.0-beta.26). Verify its unchanged SHA-256 against that page:
   `166C13B0A55B99337EA1970E8312828E819572C58E3DE6344E504664D5ACAD27`.
2. Extract the ZIP and run `SETUP-BIBLEDESK.cmd`. Choose a library folder for your reading position, notes and bookmarks.
3. Read the bundled American Standard Version (ASV) and World English Bible (WEB) offline. Explore word-study source rows, cross-references, people and places, and reference resources. A contextual word-study match is not proof of exact translation alignment.

Keep a separate backup of your library before changing or upgrading software. Local data is accessible to people with access to your device or its backups.

The one-click Windows installer is in final private validation and is not yet available for public download. It will become the primary download after physical acceptance and release approval; the portable ZIP remains the available fallback.

## One product, one roadmap

The native Rust desktop reader is the foundation. The public website is the download, roadmap and community resource hub. A new Rust-backed online reader and optional connected services are in private development, planned behind the same public website domain with guest reading and optional sign-in; the existing Next.js reader and backend are transitional. They are not the new Rust service. The current Windows download does not sync libraries with a web account. Retired assistant and legacy integration routes are not supported product features.

| Milestone | Status and direction |
| --- | --- |
| V1 – Scripture study foundation | Version 1 Windows baseline available. New installer, accessibility, study improvements, signed updates and other native platforms remain subject to validation. |
| V2 – Churches and libraries | Private loopback and fictional church prototype testing. Optional sync, church-owned or hosted services, tenant privacy, invitations, roles and shared resources are not released. |
| V3 – Mobile and displays | Private responsive Rust-backed browser prototype. Android, iOS and TV releases remain future work. |
| V4 – Deeper learning | Private source-backed study and reference prototype. Study guides, worksheets, devotional resources and print acceptance remain in validation. |
| V5 – Operations and community | Private source recovery rehearsal. Installed updates, production recovery, monitoring and support readiness remain to be validated. |

These milestones are not public release dates or platform availability promises.

## Contribute

This checkout contains the transitional website and web backend, with archived platform experiments and a TypeScript SDK. The Rust-native application and unified service are developed separately. Do not treat the archived Electron, Android or extension shells as current supported releases.

For local website development, use Node.js 24 and the locked dependencies. Use a disposable checkout with no production credentials or data.

```sh
npm ci
npm run dev -- --hostname 127.0.0.1
npm run typecheck
```

Open `http://127.0.0.1:3000`. Existing architecture, deployment and operations documents describe historical web infrastructure and may not reflect the current Rust roadmap. Do not use old assistant/provider instructions as current capabilities, or connect development instances to production data.

Use the [developer resources](https://bibledesk.up.railway.app/developers) and [feedback page](https://bibledesk.up.railway.app/feedback). Feedback is a reviewed local email draft; nothing is automatically sent or posted to GitHub. Include the version, platform and steps to reproduce, using fictional examples. Leave out names, prayer requests, private notes and credentials.

## License and source rights

BibleDesk code is [MIT licensed](LICENSE). Scripture editions, maps, lexicons and other resources have separate terms. Keep bundled credits and notices with the files. Review [ASV](https://ebible.org/eng-asv/copyright.htm) and [WEB](https://ebible.org/eng-web/copyright.htm) publisher notices, exact edition provenance and applicable territory before redistribution. The World English Bible name is reserved for unchanged text. Exact edition matching of some historical converted files remains open. KJV is withheld pending digital-source and applicable [UK rights](https://assets.cambridge.org/97805211/63347/copyright/9780521163347_copyright_info.pdf) review.

The open-source code license does not grant rights to third-party content. Additional editions are admitted only with verified source and permission.
