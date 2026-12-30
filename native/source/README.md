# BibleDesk — private V1–V5 coherent source candidate

**Source integration only. No new public release.** The public listing remains the previously pinned v1.0.0-beta.26 portable ZIP until an explicitly approved release. The server release descriptor has no new release version, public Setup or hosted sync claim. One Rust core, separate platform-tailored clients, optional server. This source kit contains no Scripture packs.

## Supported build profiles (mutually exclusive)

| Profile | Explicit locked features | Scope |
|---|---|---|
| Public WEB source | `--no-default-features --features public-web-only` | WEB-only reader contract. No ASV, sync, church, mobile fixture or private study route. Lawful exact pack admission and public hosting approval still required. |
| Private WEB study | `--no-default-features --features private-web-study` | WEB-only private study route with 209 exact publisher reference anchors. Not a public graph, not a full reference dataset. |
| Private connected development | `--no-default-features --features church-pilot,private-desktop-host,mobile-preview` | Explicit opt-in private authority/enrollment/device actor, protected host and fictional local church/mobile fixture only. No public routes, background account or data disclosure. Windows DPAPI runtime still unverified. |

Use the unchanged locked dependencies and private local development only. The root compile guards reject combining public-web-only with sync/host/church/mobile. No real credentials or production keys. The root source compile is not a native desktop build, installer, Android APK, iOS package, live Railway deployment or signing acceptance.

## Platform and release boundaries

- Native nested updater source includes the private authenticated recovery/manifest preparation and isolated runner. Existing production update hold remains. The final branded GUI/native source is coordinated separately; this root source does not claim a final Windows application, native query or installer.
- The exact iOS SwiftUI source candidate is a separate artifact (offline cache, adaptive controls, 31 authored XCTest cases). Swift/Xcode and actual iPhone/iPad acceptance pending; no IPA or signing.
- Android and TV actual private candidate artifacts are separate; Antigravity owns the remaining Android work. No store submission or assumed feature parity.
- Cloudflare and Railway source materials are separately reviewed; no new service or deployment is authorized by this file. Publisher rights, private authority, signed installer, final coherent client/server acceptance and owner approval are mandatory before any public push.
- The release-source manifest records exact source hashes and private artifact references, not an approved public release. Any earlier feature-specific README sections below are historical private evidence, not public capabilities.

## Private feedback and manual platform gates

The existing app/web and previously authorized Discord feedback source can prepare one redacted, explicitly reviewed issue. The durable private journal reserves one attempted delivery, then reconciles uncertain responses by exact opaque marker and reviewed payload digest without a second create. Actual local HTTP and restart fixtures passed; no live GitHub connector, inbox, public issue or Discord command registration has been enabled. Legacy Discord rows and private tickets remain private; the candidate's optional public-share choice is independent of owner review.

The proposed `.github/workflows/private-platform-gates.yml` is manual-dispatch only and requires explicit confirmation on a dedicated owner-controlled self-hosted Windows or macOS runner. No hosted/paid runner, public push, checkout action, token, signing, artifacts or deployment is configured. It requires a pre-staged exact independently reviewed SHA256SUMS manifest, known cached locked Windows dependencies/MSVC, or existing Xcode and a designated simulator. No runner is registered or dispatched. See release platform gates for source staging and exact hold conditions.

## Earlier private engineering evidence

This source kit exercises the Rust reader and opt-in sync boundary with fictional data. It contains no Scripture packs. The normal launcher requires the approved local inputs and will stop before binding without both. See the Sync-03 ALLY.md for the server fixture and the Sync-05 handoff for protected outbox filters. It constructs its own catalog and disposable store.

Default builds have only guest reading routes. Even with the sync-http feature, the launcher requires --sync-local <existing-folder> <deployment> to register sync routes. There is no issuer or enrollment endpoint. Only the test can seed sessions. Never point this prototype at a user library, hosted database or existing profile.

## Release identity

The private server launcher prints release.json with --version before opening packs or binding a socket. Health and readiness carry that descriptor under release. The crate version identifies the server package, API v1 identifies the protocol and V2 identifies work in progress. The pinned public listing is the beta.26 portable ZIP. No new public release, Setup, hosted sync or live website change is implied.

The website, native launcher and release notes must consume the same approved release descriptor before promotion. No AI services or sign-in requirement for reading.

## Sync-05 private native queue

NativeOutbox saves explicitly staged edits separately from the server and reader journals. An active session and collection grant are required to open, stage or preview. Recheck both before submitting one reviewed head. Sign-in, restart and consent never send an edit. The native queue requires protection. Missing keys, damaged snapshots and legacy plaintext are refused. Synthetic keys exist only in test builds. The separate prototype server snapshot remains plaintext. No production client or remote transport is enabled.

## Sync-06 private loopback client

The headless Windows fixture attaches fictional sessions before moving the server store into Axum. The client then uses the three existing HTTP routes over an ephemeral IPv4 loopback connection. Every push requires an explicitly reviewed encrypted queue head. No user enrollment, remote address, implicit sign-in upload or background retry is enabled.

## Private church pilot

The optional church-pilot feature uses the existing church-server/src/church.rs and map_pairs.rs as sibling source inputs. Keep the pinned modules beside source/ as documented in the handoff. No separate church process is started.

The default reader stays local. A private in-process operator can select one church deployment with one trusted directory. The membership route has no enrollment endpoint or shared demo identity. Only the headless fixture seeds fictional sessions. No public hosting, remote listener or production operator wizard is enabled.

## V3 private mobile preview

Build with mobile-preview and launch with --mobile-preview to serve the single-pane guest reader on ephemeral IPv4 localhost at /mobile/. Without both flags the preview stays unavailable. No publisher texts, network providers, authenticated data, signup or second service. The two fictional editions are limited to this QA build.

Use the book, chapter and verse controls or find text in the current chapter. Selecting another edition retains the verse, including numbered blanks. Notes and saved verses last only in the current tab and clear on reload. Save copy retains one verified fictional chapter on explicit request. If the network fails, select Read saved copy while the page is still open. Offline cold start is unsupported.

## V4 private study worksheet

In the same mobile preview, select a populated verse and open Study. The worksheet separates the exact fictional source text from editorial links and a blank exercise. Follow a link in the same edition or choose Print worksheet. Escape returns to Study. Only the chapter reader supports saved copies. Study needs the local server. No account, guest draft or publisher material participates.

Run the focused check with an existing Playwright and a disposable TEMP folder. Use `node tests/rust-mobile.mjs <exe> --study` and then `python -B tests/study_pdf.py <TEMP>` where PyMuPDF is already available.

## Private Windows client integration 01

The Desktop Notebook can review one saved note, bookmark or position on an exact historical bundled ASV or WEB passage. The review is local. No desktop session issuer is attached, so the control cannot queue, upload or fetch a record. Sign-in and journal changes never start sync. The private HTTP test attaches only a fictional verified session.

In Study context, Start reference worksheet creates a new, unsaved study guide. The worksheet contains the edition fingerprint, selected citation, available local cross-references and an exercise. Review it in Documents before saving or exporting. No verse text, alternate edition, raw labels or private journal entry is automatically included. Close the current document first.

## Private support rehearsal 02

Windows Help → Feedback and the website feedback overlay prepare a reviewed draft for shadowwalkernc@muse.ai. Sharing a redacted summary with the ShadowWalkerNC/BibleDesk issue tracker is optional. Editing resets review. Only the user can send an email from the mail app. Neither copying a draft nor requesting that app confirms delivery.

The local reviewer tool accepts the copied preview only. It does not listen for mail, contact GitHub, open pull requests or collect diagnostic files. Use only fictional feedback. Build tests/support-draft.rs with rustc --edition=2021 in a disposable directory and run `node tests/support-rehearsal.mjs <absolute-driver-path>` with Node 24. The web directory contains a route overlay for the pinned V1 site, not a standalone application.

For the opt-in restart drill run `node tests/support-restart.mjs <empty-private-QA-directory>` with Node 24 and built-in SQLite. The test creates fresh synthetic fixtures and retains them for inspection. The desktop and web forms do not open this journal. No real inbox or profile is supported.
