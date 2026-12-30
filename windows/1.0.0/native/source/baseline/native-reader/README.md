# BibleDesk native reader

Rust desktop reader and optional loopback web preview. See [READING.md](READING.md), [STEP.md](STEP.md), [TRANSLATION-PROVENANCE.md](TRANSLATION-PROVENANCE.md), and [WEB-READER.md](WEB-READER.md). This is a development source tree, not a public release or installer.


The separate loopback Rust web reader now exposes a bounded public STEP original-language verse study route using the same verified local index adapter as native desktop. It shows exact equal-number source rows, gloss/IDs/morphology, source provenance and lexicon details, with no claim of word alignment. No profile data, external assets or remote connections. See [WEB-READER.md](WEB-READER.md).

## Private R3 update review

Settings → Software updates explains why automatic updates are disabled. This version cannot guarantee restoration after an incomplete setup or a change to your library format. Checking for or applying an update is unavailable on both channels. You can continue reading without an account or an upgrade.

## Private transaction rehearsal

Automatic updates remain disabled. The recovery prototype runs only in Rust tests on disposable folders. It never installs software, starts a reader or changes an existing library. The new private executable contains the recovery hold and excludes the experimental transaction code.

## Private R3 edition comparison

The optional desktop Cargo feature `publisher-review` adds a comparison in Library → Translations. The default build has no comparison or additional assets. In an authorized local review build, open a historical ASV or WEB passage and select Compare. Only the corresponding reviewed file under `publisher-review` beside that build is eligible. Keep the two dated review files separate from historical inputs. Read-only slot navigation includes numbered blanks. Closing the comparison leaves the active edition, study entries and reading progress alone.

This preview uses the dated eBible.org plain-text 66-book selections. It omits other publisher books and formatting. It is private QA only. The feature does not approve redistribution or migration.

## Separate reading in private QA

Enable the desktop feature `publisher-reading` only in an isolated review build. It includes `publisher-review`. Open the historical ASV or WEB, then choose Library → Translations → Compare. Select a numbered slot with text and choose **Read separately**. The first visit starts at that slot. Later visits resume this dated edition’s own position. A blank has no readable target. Compare alone never activates a new edition.

In Library, expand **Local edition receipt** for the source and file location. Choose **Return to original library** to continue the original passage. A normal restart still opens the original profile. These separate local files are unencrypted. Back up each edition folder separately. No automatic copying, migration or public distribution is included.

## R3 private feedback draft

Help → Feedback (F1) prepares an Issue, Idea, Praise or Question for the BibleDesk support inbox. Review the text and choose whether to allow a redacted public issue. Copying or requesting an email draft does not submit it. Sending from your email account reveals your address. Keep private material out of reports.
