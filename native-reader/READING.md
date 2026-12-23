# Reading preferences and verse annotations

In the reader, open **Settings**. If the full workspace is open, choose **Close workspace** first. Type a setting name, adjust the preview, then choose **Apply settings**. **Cancel** discards edits. **Reset preferences** stages the original defaults for review. Apply to save that reset. This leaves saved passages, notes, bookmarks, tags, highlights, library registrations and the separate workspace-mode preference alone.

- Set the reading size, verse padding, paper or night page and proportional or monospace text. The reading theme applies to the reading page. Comparison and size shortcuts remain available for the active session.
- Set note editor size and monospace independently. Original word size controls selectable tokens in Word study. The existing script font fallback stays in place.
- Select Last used, ASV or WEB for the next launch. Select whether verse clicks open the inspector. Inspect and Ctrl+I still work manually.
- Recent Bible searches are off by default. Enable them to remember up to eight queries in memory on the current reader. Select a recent term to put it back in the search box. Apply with recall off to clear the list. Search terms are excluded from the preferences file. Verse navigation and resume still work separately.

Open **Bookmarks and notes** for a verse. Save or discard any note edits before choosing **Colors and tags**. Enter up to twelve comma-separated tags, each up to 36 characters. Choose Gold, Mint, Sky, Rose or No color and **Save annotation**. The filter searches tag text, edition and reference. A color filter narrows that list. Selecting a matching entry opens that exact verse in the current edition. Open the corresponding translation first for disabled entries. No annotations transfer between editions. Save edits before leaving this screen.

Version 1 files use the journal extension state.preferences.json and state.annotations.json. The existing highlights file remains readable. Explicit color or tag edits override that verse's older mark in this reader. Older builds cannot see the newer overrides. The versioned files are checked before replacement. Unexpected versions and unreadable files block changes to the affected data.

## Limits

ASV and WEB provide plain verse text and identifiers without verified headings or red-letter attribution. The reader does not infer either. The controls do not change system fonts or install fonts. Span tagging, custom palettes, cross-edition mapping and a general backup manager are outside this workflow.

## Shared verse jump and parallel chapter

Ctrl+G focuses the reference entry; type a book abbreviation and chapter:verse, then Enter (for example Jn. 3:16). The same exact reference resolver is used by the loopback reader. Ambiguous or unavailable verses report an error. In the desktop Study workspace, choose Compare / size, select another edition, and turn on Parallel. The comparison uses the union of exact verse references in that chapter. If a verse exists only in the alternate edition, its primary cell says Verse unavailable; it cannot be selected as a primary-edition verse. Compare numbers are not word-alignment assertions. John 5:4 and Romans 16:27 are useful alternate-only examples in the bundled texts.

## Durable notes and bookmarks

The native review stores notes and bookmark changes in the existing `study1` journal. Unicode, line breaks, deletion records and edition-specific keys remain readable. The shared repository rejects stale writes if any recorded bytes changed, even when the file length is unchanged. This does not transfer notes to the web preview, alter the backup format, or merge studies across editions.

## Directional cross-reference collections

Open **Cross-references** under the reader. Enter the path of a trusted local `.tsv` (edition, from, to columns) or `.json` (source reference mapped to a list of target labels), then choose **Load links**. This registers the collection for the current edition; repeat in the other edition when needed. Links also appear in the study margin and Linked Scripture. The original target label and list order are retained. Select an available reference to jump to it, or the start of a complete same-chapter range. Unavailable/ambiguous targets remain visibly disabled. Reverse links, cross-chapter ranges and alternate versification are not invented. Imported source text is not included, and the reader accepts only bounded local files.

Local developer fixture used in private review: `src/data/lexicon/cross_references.json` in the checkout, SHA256 `85C75FA805B05C23A8D302D79899B69644459476718368F1FFBF13F0324E8975`. The legacy file was transformed from an unpinned Scrollmapper snapshot of cross references; it dropped negative votes and capped each source at 15. OpenBible publishes its primary reference data at https://www.openbible.info/labs/cross-references/ under CC BY 4.0 (https://creativecommons.org/licenses/by/4.0/). The exact legacy upstream snapshot is not known, and the file is neither embedded nor copied into the review package. A verified upstream snapshot, reproducible transformation, and attribution/license review are required before distributing a bundled copy. No ESV verse extracts are included.
The importer limits JSON to 40,000 source records, 500,000 total target labels and 512 outgoing links per source; each same-chapter range may contain at most 512 verses.

## Gospel of John reading plan

In Study workspace, choose Reading plan. Continue next chapter opens the first unfinished chapter, and Mark current chapter complete saves privately when you finish. All 21 chapters can be selected manually in the list. ASV and WEB share progress. Short original reflection prompts are optional guides for your own notes and do not claim a theological interpretation or generate text with AI.

Existing three-day progress is read intact. If no later chapter is marked, the original three-Boolean array remains the on-disk format. New progress at chapters 4–21 uses a version 2 object in the same known backup member, state.john-1-3.v1.json. Earlier readers may fail closed when reading that object; they cannot continue the expanded plan. Keep the new review on its own profile; no auto migration occurs. Unknown versions, oversized or changed files block replacement.

## Historical and scientific context

In Study workspace, choose Evidence context and explicitly load a trusted local evidence JSON collection. Blank search shows records attached to the exact currently available reference. Search filters cited records by title, publisher, description and uncertainty; available anchors navigate in the selected edition. Source URL, source role, rights, observation, suggested interpretation, uncertainty and the editorial link basis are displayed independently. Links are plain text; no URL opens or remote material downloads automatically. The context is not an assertion of proof. The import accepts at most 256 KiB and 128 records with bounded fields and typed provenance.

Private local acceptance fixtures are deliberately not bundled. Supply only authorized local records; check record-specific rights. Neither evidence records nor external source assets are distributed by this native reader.

## Study context (source after v10)

In Study workspace, choose Study context. This panel combines the selected exact verse, configured alternate edition, directional links and any explicitly loaded contextual evidence. It shows scripture and context as separate source categories, including visibly missing alternate verses, missing collections, unavailable outgoing references and cited uncertainty. Links open their available active-edition target. The panel limits its previews to 16 links and 12 evidence items; use the dedicated panels for more. It can display only the saved note/bookmark for the same exact edition and verse. An unsaved edit, other edition note, or unavailable private store is not substituted. Edit selected verse note opens the existing editor. No new storage, remote fetch, public endpoint, serialized private notes, or automatic inference is added.

Study context also provides Open original-language Word study, which opens the existing STEP panel at the unchanged selected English reference. STEP uses equal reference numbers only, not English word alignment. Start study guide with selected verse opens the existing document editor with one cited public-domain verse; an existing draft retains all writing and may receive the explicitly selected quote after deduplication. No notes or contextual research automatically enter the document.

## Private local third translation review (Darby)

BibleDesk v11 already supports a third or additional translation through Add translation. Choose that control, paste an absolute trusted local TSV path, and choose Import. The selected edition appears in the translation heading; search and exact reference jumps work in that edition. Use Compare / size and select ASV or WEB for exact reference comparison. Switch to ASV or WEB using Read ASV/Read WEB; Imports > Open Darby returns to the registered edition and saved verse. The registration stores the local path, not a copied source. Keep the original file in its location.

Third-translation acceptance uses a separately supplied trusted local TSV. A source version label does not establish digital source rights. The fixture is not distributed.

## Persistent private evidence registration (v12)

In Evidence context, enter a trusted local JSON path and choose **Load local evidence (register)**. The path, exact SHA-256 digest, byte length, record count and declared source provenance are saved in the existing private library registration file; the collection content is not copied. On future launches and edition switches, only the exact registered bytes are accepted. A missing, malformed or changed file leaves evidence unavailable and the registration intact; there is no silent fallback to another collection or automatic fetch.

If the original collection moved, paste the new path and choose **Reattach same collection**. The digest, size and record count must match exactly, even if a changed file remains valid JSON. To use a different collection, choose **Forget evidence registration** and explicitly register the new source. Forget removes only registration metadata; the input file remains unchanged. No network/UNC or linked/reparse path is accepted. The reader does not authenticate the source or interpret its claimed rights merely because its digest matches.

Existing library files without an evidence field remain readable. The existing known backup member includes only the registration metadata, not the external JSON or its contents. Retain the original input separately. A recovered profile can reopen the exact source or explicitly reattach a matching file. The older v11 reader rejects an unfamiliar registration field rather than rewriting it, so use the new review with its distinct profile; no silent migration or downgrade is intended.
## Compact reader fallback (source after v12)

The desktop study-workspace preference is not the same as the layout
currently rendered. When the window is below the wide workspace threshold,
BibleDesk uses one compact reader instead of a clipped full desk. Prayer
Atlas, Documents, Inspect, Compare / size and Go to verse remain available;
note badges and verse-click inspection follow the actual compact layout.
Parallel columns and continuous desk mode do not force a compact pane.
Widen the window again to restore the saved workspace preference and
comparison. Ctrl+I and Alt+Left/Right retain their behavior. Headless
narrow/wide transition acceptance passed; physical small-screen rendering
and RTL/a11y remain separate review.

## Search and exact reference jump within Study workspace

The Find / jump field is available both in the clean reader and expanded
Study workspace. Press Ctrl+G or Ctrl+F to focus the same accessible field.
For an exact reference, enter e.g. Jn. 3:16 then Enter or Go to verse; for
words, enter the text and Enter or Search. A leading = invokes indexed
whole-word search for bundled translations. Search results do not navigate
until a result is selected. Settings is accessible inside the desk without
closing it. Book/chapter selectors have their associated visible labels.
The selected reference, saved desk mode, and applied reading preferences
survive reopening. The expanded reading page remains available explicitly.
