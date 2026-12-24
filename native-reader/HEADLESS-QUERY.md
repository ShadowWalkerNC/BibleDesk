# BibleDesk headless public query (candidate)

One Rust executable, same verified embedded edition loader, reference resolver and STEP index as the reader. No network, profile paths, credentials, church membership, arbitrary shell operations or writes. It does not start the desktop GUI.

Run from native-reader/desktop (after offline locked build): 

```powershell
cargo run --offline --locked --bin bibledesk-query -- capabilities
cargo run --offline --locked --bin bibledesk-query -- verse ASV "John 3:16"
cargo run --offline --locked --bin bibledesk-query -- word-source ASV "Genesis 1:1"
cargo run --offline --locked --bin bibledesk-query -- occurrences WEB G3056
```

Each call returns a versioned JSON envelope, ok/data or ok/error, exit 0 or 2. Exact input and edition validation; bounded search/occurrences 50, source rows 100, lexicon preview 4000 chars. Source row matching is contextual, not exact English alignment. Edition manifest includes historical source and redistribution review status.

MCP adapter can call these named operations without adding file/profile or shell access. No MCP protocol or private Church API is implemented by this candidate. Keep authenticated operations separate with explicit roles, audit, expiry and confirmation for writes.

QA: focused three new contract/catalog/STEP tests; actual packaged executable stdout JSON and nonzero invalid input checks required before marking verified. No test results claimed at source preparation.
