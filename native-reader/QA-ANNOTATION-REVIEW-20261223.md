# Annotation and bookmark findings — proposed review work

Baseline: draft PR #9 at `7accf0d613d33393e292fa4a20731b574bc8b1f2`. Evidence: disposable v21 native test and exact source review. This is a proposed fix plan, not completed live acceptance.

## Observed problem
Tester saw "Annotation saved" followed by an empty saved-annotation list, and could not verify reopen or removal. Source inspection shows an empty highlight/tag style may be persisted and hidden by the list filter. Bookmarks and annotations use separate repositories; possible mis-targeted clicks must not be conflated with data loss.

## Proposed implementation
- Empty first save gives clear feedback; explicit clearing reports "Annotation cleared", not "saved". Preserve existing legacy highlight masking semantics.
- Make Bookmarks/notes and Highlights/tags distinct, show the actual saved item, reset or explain filters, and offer clear/remove at the appropriate scope.
- Check stale-write detection and exact edition/passage keys; never alter private notes or profile data.

## Acceptance
Using a fresh synthetic profile: create bookmark and note; save color/tag annotation; locate each in the correct list, reopen app, navigate exact reference, remove only the test records, and verify they stay removed. Confirm empty save does not claim a visible item. Test filters, legacy highlights and errors. A new isolated annotation regression passed in the combined Rust test run; the broader import/search/reopen scenario had a missing expected bookmark control and requires investigation before integration. No production data or release.