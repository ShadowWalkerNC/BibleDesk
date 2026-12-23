# Offline STEP word study

The English reading page opens on its own. Click a verse and choose **Word study** in the inspector. Ctrl+I toggles the inspector and Escape closes it. On a wide screen, **Study workspace** keeps the tools alongside the text. Choose **Close workspace** to restore reading mode. The last mode is saved separately from study records.

Select a source word. The pane shows the original reference, transliteration, contextual gloss, grammatical code and source tags. Hebrew and Aramaic run right to left as consonants. **Source and variants** exposes the complete source row, including pointed forms. **Copy source form** retains the supplied Unicode. Display of pointed text and mixed-direction punctuation remains limited by egui. The Greek edition field preserves the witnesses for each reading. Repeated words, variant readings and compound components retain their own source identities. The row count includes variants.

Use **Next hit**, **Next book**, the book filter and the paged occurrence list. **Back one passage** returns through reading history. Try H0430G in Genesis 1:1, then Exodus 1:17. G2316 occurs in John 1:1 and Acts 1:3. Search by exact extended identifier, original spelling or morphology such as m:N-NSM. Form search case-folds and removes combining marks, accents, punctuation and separators. It is not a lemma inference. The English search box accepts =beginning God for indexed all-word search in ASV or WEB. Plain text retains substring search. Results show up to 50 previews.

## Provenance and coverage

Data created by STEPBible.org based on work at Tyndale House, Cambridge.
[Official repository](https://stepbible.github.io/STEPBible-Data/) under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/).
[Snapshot 5de0a47f35f0fc13dfe1430d104e5db8a4285f9c](https://github.com/STEPBible/STEPBible-Data/tree/5de0a47f35f0fc13dfe1430d104e5db8a4285f9c).
BibleDesk extracted and indexed token rows and brief lexicon records, retaining their tab-separated fields and normalizing line endings. Headers, summary and interlinear display rows are excluded. No endorsement implied.

The [manifest](STEP-manifest.json) pins the URLs and SHA-256 hashes of all eight inputs and identifies the derived pack and sections. The four TAHOT volumes contribute 305,648 rows. The two TAGNT volumes contribute 142,095. TBESH and TBESG contribute 11,682 and 11,035 brief lexicon records respectively. There are 31,219 distinct primary verse numbers and 17,041 indexed Strong identifiers. A row can contribute several identifiers. Fourteen records have blank tag fields. The manifest lists 26 identifiers without an exact dictionary key. No substitute is guessed.

The primary STEP reference uses NRSV numbering. Alternate Hebrew and Greek numbering stays in the source ID. Only matching book, chapter and verse numbers link to ASV (31,085 of 31,086) and WEB (31,094 of 31,098). Number matches do not establish identical textual content. English words have no alignment tags here. An unavailable target stays disabled. Other imported editions need explicit versification mapping.

## Rebuild

From native-reader with the existing Python 3.12 standard library, run python step_import.py --fetch to download missing inputs from the pinned official repository. Without --fetch the importer reads only target/step-*.txt. It rejects checksum mismatches. It writes a temporary pack then replaces desktop/step.pack atomically. The importer never opens personal notes or settings. The old nine-token JSON is unused.

Build using cargo test --offline --locked --manifest-path desktop/Cargo.toml -j 1. The build script checks the pack hash against the manifest with Python. A missing or invalid pack leaves basic reading and substring search available, with a warning and no STEP navigation. Full-corpus acceptance tests deliberately require valid assets. Rust embeds immutable data, binary-searches fixed verse offsets, reads only the requested token and dictionary slices and opens search metadata on first use. No Python or network access is required at runtime. The selected English edition still parses at load. There is no explicit memory mapping of private files.

## Lexicon search

Open Inspect or Study workspace, choose Lexicons and enter a word such as logos. The Both filter searches across the Hebrew/Aramaic and Greek resources. Choose Greek or Hebrew / Aramaic to narrow the results. Multiple complete terms must all match. Select a result to see its source code, gloss and exact tagged occurrences. Open a numbered occurrence, use Back one passage to return, then Back to results to restore the list. IDs without a matching occurrence remain readable.

The importer runs lexicon_index.py after verifying the pack. Run python lexicon_index.py separately to refresh desktop/lexicon.index from the local pack without fetching anything. This derived index contains 62,418 searchable terms across 22,717 records, keyed by extended Strong IDs and associated with the parent pack SHA-256. It indexes brief glosses, transliterations, headwords and identifiers. Longer source definitions are available on opening an entry. The index has SHA-256 5e947542b3b407b0b81618f109b1e7d48186cc6a88002181d677c94ead207aca for the documented snapshot.

Generated pack and lexicon.index are not tracked. A fresh source checkout can compile without these assets; original-language search is disabled with an explicit recovery message until both verified resources are available. Run python step_import.py --fetch before full-corpus tests; lexicon_index.py can regenerate the lexicon from a verified local pack. The obsolete sample step.json is not distributed.
