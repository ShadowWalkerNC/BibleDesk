# Native local browser reader

This is an optional Rust-only loopback preview for the **bundled public-domain ASV (1901) and WEB** texts, not the existing hosted Next.js app or a production server. It shares the catalog loader with the native desktop reader and does not read or write any study profile, open external module files, sign in, call AI, or contact the internet. It requires no new dependencies beyond those already used by the desktop crate.

From `native-reader/desktop`, launch in a terminal:

```powershell
cargo run --offline --locked --bin bibledesk-web
```

Open the printed `http://127.0.0.1:<port>/` address in your browser. The port is chosen automatically. Select ASV or WEB, select a book, enter the chapter, and choose Read. Previous/next chapter links follow the catalog across books. Search an edition by words or a reference, then select a result to jump to its verse. Results show at most 50 previews. Stop the server with Ctrl+C in the terminal. Launching the ordinary desktop binary is unchanged (`cargo run --offline --locked` from desktop package).

The listener binds only IPv4 loopback and refuses command-line arguments. It implements a small bounded HTTP/1.1 GET-only local preview, checks the exact loopback Host and same Origin if present, and returns no-store HTML with escaped text, content-security policy and no scripts/external assets. Each connection is closed after one request. Requests have an 8 KiB header cap and 2-second deadline. It is a single-process serial prototype, not suitable for exposed LAN/public use. There is no auth/TLS; visible Scripture is repository-bundled ASV/WEB with historical converter provenance verified; official edition fidelity and distribution review remain open; original-language source and dictionary material use attributed STEP CC BY 4.0. Do not expose it through port forwarding/proxies. Private study notes, login, shared library, export, and production service are out of scope. No user settings are changed.

Text source notices remain in the repository and existing review package. The World English Bible name is a trademark of eBible.org; no endorsement is implied.

Run the focused tests without rebuilding the GUI binary:

```powershell
cargo test --offline --locked --bin bibledesk-web -j 1
```

Physical browser interaction, mobile layout and production hardening are separate acceptance work.

## Acceptance record (Windows local review)

- `cargo test --offline --locked --bin bibledesk-web -j 1`: 2 passed, 0 failed; real bundled ASV/WEB counts 31,086/31,098, chapter/verse-link search, invalid and duplicate queries, cross-origin and wrong Host refusal, POST refusal.
- `cargo build --offline --locked --bin bibledesk-web -j 1`: succeeded. Separate debug executable 13,436,416 bytes. No new dependency compilation or GUI build was needed.
- Started the actual executable and made five real HTTP requests to its selected 127.0.0.1 port: Genesis home, WEB John 3 verse 16, ASV John 3:16 link, absent profile route, and CSP header all passed. Stopped that server process after verification. No physical browser or user profile was opened.

## Study workflow: quick jump and exact comparison

Choose an edition and use Go to verse (for example `Jn. 3:16` or `1 Cor 13:4`). Ambiguous or missing references show an error rather than guessing. A successful jump identifies and highlights the selected verse. Search recognizes exact references through the same shared native resolver before falling back to substring text search. Select Compare ASV and WEB to see both editions across the complete chapter. The comparison preserves verse identifiers available in either edition and marks a missing side as unavailable: try ASV John 5:4 (WEB only) or WEB Romans 16:27 (ASV only). These are reference-number comparisons, not word alignment. Previous/next chapter preserves comparison mode. Browser print styling removes controls and keeps paired rows together where possible; physical printing is not verified.

The native core now supplies the same resolver and exact-reference union to desktop and loopback reader. In the desktop study workspace, parallel mode also shows verses missing in the primary edition rather than silently dropping them. Ctrl+G focuses the same verse-entry box as the Go to verse command.

Latest targeted results: native pure shared comparison test passed; desktop secondary-only verse headless render passed; loopback test set 2/2 passed including both real alternate-only examples, ambiguous/missing references, Host/Origin refusal and POST refusal. Native full headless regression 23 passed, zero failed, one explicitly filtered hardlink fixture because the current tool sandbox denied synthetic hardlink creation before reaching the safety assertion. Production hardlink checking remains unchanged. Physical desktop/browser rendering and print/RTL still require review.

## Public original-language study (web v3 source)

From the selected verse, choose **Original-language study for selected verse**. Or pick any available verse under the chapter's Word study links. The browser shows the original selected ASV/WEB verse, then original-language source rows for that exact equal-number reference from the same verified native STEP pack used on desktop. Greek and Hebrew/Aramaic script remain Unicode logical order with HTML direction metadata; transliteration, gloss, morphology, Strong/STEP IDs, exact brief lexicon details, and escaped original row/variant details are available. No claim of English-word alignment or identical versification. Source rows stay distinct and a missing reference is not synthesized. Source preview is capped at 100 rows, 8 lexicon IDs per row with a bounded preview. Use native desktop for full index interactions.

Attribution: STEPBible.org data based on work at Tyndale House, Cambridge (CC BY 4.0). See STEP.md and STEP-manifest.json beside the review executable for precise source versions and data transformations. The source URL and license are printed as text; no external resource is loaded or called. A missing or unverifiable pack produces an explicit unavailability message. Public source data only; no new private profile, note, import, account, or storage route. Host/Origin restrictions, no-store and strict content policy remain unchanged.

Search accepts an optional leading = for indexed whole-word search using the same bundled index as desktop. Ordinary search remains available. Physical browser and RTL visual rendering are not established by HTTP tests.

Acceptance: direct live loopback HTTP route test checked real Genesis 1:1 Hebrew source rows/H0430 family, John 1:1 Greek/G3056 and brief lexicon detail, missing Acts8:37, rejected unknown profile query, selected-verse Word study link, no-store and content policy. Existing web regression continues to pass. No live server is left running.
