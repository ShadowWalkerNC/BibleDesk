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

## Focused repeat, isolated combined candidate
`import_search_click_and_resume` exited 101 after 18 seconds (0/1 passed), missing the `Bookmark | Field Notes` control following the synthetic filtered-list workflow. `empty_annotation_does_not_report_visible_save_and_clear_masks_legacy` exited 0 (1/1, 0.31 seconds). The empty-save fix does not establish bookmark persistence or reopen/removal; the filtered-list failure remains a release blocker.


## Owner-approved implementation and combined retest (Dec 23, 2026)
The notebook uses compact spacing at short viewport heights; saving a bookmark/note exposes the Saved passages list while bookmark removal preserves the active filter. Empty annotation saves no longer falsely claim an item; clearing retains legacy masking and appears separately from bookmarks.

The isolated combined source candidate (both #12 and #13 applied over #9) compiled and ran all 44 native desktop tests: **37 passed, 2 failed, 5 ignored**. Both previously reproducible regressions, `first_launch_layout_and_shortcuts` and `import_search_click_and_resume`, passed. The latter additionally checks persisted bookmark and note directly after reopening, then exercises filtered UI open/remove. The empty-annotation and compact-desk regressions also passed. Two remaining failures are test setup: synthetic hardlink permission denied; trusted canonical cross-reference fixture unavailable. Five tests are explicitly ignored pending trusted fixtures. This combined result is not a claim that each standalone branch was independently built. Live Windows GUI acceptance of the rebuilt package remains pending; no merge, deployment or release.


## Physical Windows v23 review
Exact rebuilt v23 SHA-256 `0C98127C7177CAF69B4BA1A00534330072FFAFBB249C2B0EAD4A8534041F1FF5` opened with a new disposable profile. Actual 1280-wide maximized view: Add bookmark created `Bookmark | Genesis 1:1 (ASV)` in Saved passages; checked Bookmarks only, selected the saved item, returned to Notebook with filter retained, removed only the synthetic bookmark; list then correctly reported no bookmarks or notes. Empty annotation save showed `Choose a color or add a tag before saving.` Gold selection + Save annotation immediately showed Genesis 1:1 (ASV) | Gold and Clear annotation; clearing showed `Annotation cleared` and empty list. Personal note input via automation failed to type, so live typed note and physical app restart remain unverified, while the combined source test passed note persistence after reopen. No user data touched.


## Final combined v24 native suite
Exact latest test executable completed all 45 tests: **38 passed, 2 failed, 5 ignored** in 153.06s, exit 101 due to the unchanged unavailable hardlink and trusted canonical reference fixture tests. Both previously failing viewport/bookmark workflows and the new compact Atlas scroll test pass. The two fixture failures and five ignored gates remain explicit; no release approval or deployment.
