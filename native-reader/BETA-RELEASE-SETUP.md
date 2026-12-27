# BibleDesk Windows Beta — Release & Local Self-Host Setup

This document describes the source-backed build layout, responsive UI breakpoints, and optional local Church server setup for the **BibleDesk Windows Beta** (`native-reader/desktop` + optional `bibledesk-church-server`).

> **Scope & Safety:** Source-only reference and education. No AI theological interpretation, no required account for offline reading or personal study, and no unlicensed/held texts (`step.json`, `mhc-verse-anchors.tsv`, `MHC-LOCATOR-MANIFEST.json` remain excluded until rights are validated).

---

## 1. Responsive Desktop UI Breakpoints (Logical Pixels)

The restored Dec 24 visual identity (warm cream `#FAF7ED` paper, deep navy sidebar with gold `LOCAL STUDY` accent, serif `32pt` chapter headings, `~740px` reading measure, unboxed verses) uses these exact logical breakpoints in `native-reader/desktop/src/main.rs` and `workspace.rs`:

| Region | Condition (Logical Pixels) | Behavior |
|---|---|---|
| **Left Navy Sidebar** | Window width `>= 820px` (and not in Focus/Desk mode on Read) | Full labeled deep-navy navigation rail (`Read`, `Notebook`, `Prayer Atlas`, `Church`, `Library`, `Settings`, `Documents`). Remains visible at `1280×720` @ 150% DPI (`853×480` logical). |
| **Top Menu Bar** | Inner menu-bar width `>= 820px` | Expanded `File / View / Study / Preferences` buttons (e.g., `1400×840`+ @ 150% DPI, or `1280×720` @ 100% DPI). Below `820px` inner width (including `1280×720` @ 150% DPI where inner width is `~819px`), collapses cleanly to a single `[Menu]` button while keeping the navy sidebar. |
| **Study Panel** | Central available width `>= 900px` **and** available height `>= 460px` | Docks as a right-hand side drawer (`Word / References / Sources / Notes / More study tools`) beside Scripture. Below either threshold, opens as a compact bottom sheet (`<= 50%` height) so the active verse remains readable above it. |
| **Compact Navigation** | Window width `< 820px` (e.g., `900×600` @ 150% DPI = `600×400` logical) | Collapses to `[Menu]` + `[Navigate: <Destination>]` with a single-row reader toolbar and protected reading floor. |

---

## 2. Running Offline (Default, No Server Required)

BibleDesk works 100% offline with its 7 bundled public-domain / lawfully licensed packs (`ASV`, `WEB`, STEP TAHOT/TAGNT `step.pack`, `lexicon.index`, OpenBible `xref-ordinal.tsv`, STEP `tipnr-person-place.tsv`, Easton's 1897 dictionary):

```cmd
BibleDesk.exe "%LOCALAPPDATA%\BibleDesk\reading.state" ASV
```

Personal highlights (`*.highlights.json`), margin notes/bookmarks (`*.study`), and reading position (`reading.state`) remain strictly local on the user's device.

---

## 3. Optional Self-Host Local Church Service (Loopback Review)

Church features are strictly optional and fail closed when unauthenticated (`HTTP 404` on `/api`). Stopping the server never interrupts offline Scripture reading or private notes.

1. **One-click verified launch** (from the release package folder):
   Run `bibledesk-review-launcher.exe`, which verifies SHA-256 hashes in `review-launch.json`, starts `ChurchService\bibledesk-church-server.exe` on `127.0.0.1:45819`, and opens `BibleDesk.exe`.
2. **Manual local server start:**
   ```cmd
   ChurchService\bibledesk-church-server.exe serve "<path-to-church.sqlite>" 45819
   ```
3. **Bootstrap first Owner account (CLI only):**
   First register a local account via the web UI (`http://127.0.0.1:45819/`) or the native **Church** tab, stop the server, then run:
   ```cmd
   ChurchService\bibledesk-church-server.exe bootstrap "<path-to-church.sqlite>" "<username>" "<Church Name>"
   ```
   Restart `serve`, then sign in from the native **Church** tab (`Use local service` on port `45819`).
4. **Role scoping & sign-out:**
   - Members can read published updates (`feed`) and cannot create/publish drafts (`404` fail-closed).
   - Owners/Staff can create and publish announcements, devotionals, and sermons.
   - `Sign out` / `Sign out all devices` clears the local session and removes private church data from view.

---

## 4. Verification & Deferred Scope

- **Verified:** 7-pack Windows release binary, `11/11` targeted desktop regression tests, `bibledesk-review-launcher.exe` manifest verification and startup, live native Church tab pairing (`127.0.0.1:45819`) with Owner sign-in, Member role denial, Sign out, offline fallback after server stop, and private highlight/note restart persistence on a disposable profile.
- **Deferred (not claimed):** public/LAN remote hosting, two-device TLS pairing, physical mobile/TV hardware acceptance, gamepad expansion, and unverified KJV/held commentary inclusion.
