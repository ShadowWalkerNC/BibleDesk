# Responsive viewport findings — proposed review work

Baseline: draft PR #9 at `7accf0d613d33393e292fa4a20731b574bc8b1f2`. Evidence: real v21 review on a disposable local profile, followed by an isolated v22 source/build candidate. This is a review proposal, not a release or already-verified fix.

## Observed failure
- Tester reported clipping at 1280×720: chapter text, Study action, Prayer Atlas right pane, second translation card and annotation controls.
- Back was only discovered by hover; previous verse and navigation history have different actions.
- Narrow-window and global-theme acceptance not completed.

## Proposed implementation
- Fit the OS work area, allow a practical smaller window, use the actual allocated/clipped viewport instead of unconstrained child width.
- Keep one toolbar menu implementation; collapse into a named menu when space is limited and retain a visible Back action.
- Dock study tools at the bottom on narrow widths; avoid horizontal overflow; stack Library and Prayer Atlas cards when columns cannot fit.
- Retain readable day/night palette and single-pane reader.

## Required before approval
Render at 1280×720, 900×594, and a narrow supported window; verify all essential controls and verse text within visual bounds, both themes, search/jump/back, word inspector, library editions and Prayer Atlas. Repeat after resizing. Compare original and revised visuals with disposable data.

An isolated compact-toolbar candidate compiled offline. A subsequent combined source test run reported a first-launch layout assertion mismatch (expected prior wide menu count, compact menu now present), to be reconciled against actual functional acceptance. No live v22 pass is claimed here. No production changes.

## Independent focused recheck
The existing combined candidate test executable was rerun for `first_launch_layout_and_shortcuts` with a single test thread, waiting for process completion. It exited 101: 0 passed / 1 failed, 43 filtered, 12.24 seconds. The viewport expectations observed 10 named controls rather than the 14 expected by the former layout. This confirms the test mismatch reproducibly; it does not prove the four menu items are inaccessible in a real window. Require a visible compact-menu interaction test with all intended commands reachable before changing or approving the expectation.

`compact_saved_desk_preserves_reader_tools_and_restores_wide` independently passed (exit 0, 1/1, 57.33 seconds). It does not supersede the first-launch layout failure or actual v21 screenshot clipping; both viewport and compact-menu functional acceptance remain required.


## Owner-approved implementation and combined retest (Dec 23, 2026)
The reader uses actual clipped allocation widths, safe compact toolbar and accessible labeled back, docked study tools, narrower content margins, stacked Library and Prayer cards. The new narrow menu test clicks Menu and checks all four child menu controls are visible.

The isolated combined source candidate (both #12 and #13 applied over #9) compiled and ran all 44 native desktop tests: **37 passed, 2 failed, 5 ignored**. Both previously reproducible regressions, `first_launch_layout_and_shortcuts` and `import_search_click_and_resume`, passed. The latter additionally checks persisted bookmark and note directly after reopening, then exercises filtered UI open/remove. The empty-annotation and compact-desk regressions also passed. Two remaining failures are test setup: synthetic hardlink permission denied; trusted canonical cross-reference fixture unavailable. Five tests are explicitly ignored pending trusted fixtures. This combined result is not a claim that each standalone branch was independently built. Live Windows GUI acceptance of the rebuilt package remains pending; no merge, deployment or release.


## Physical Windows v23 review
Exact rebuilt v23 SHA-256 `0C98127C7177CAF69B4BA1A00534330072FFAFBB249C2B0EAD4A8534041F1FF5` opened with a fresh disposable profile. Maximized 1280-wide view: reader text wraps within bounds, Notebook and annotations show filters/list, both ASV and WEB edition cards fit, WEB switch works, right Study panel visible alongside readable chapter, Prayer Atlas map and request list visible. Remaining FAIL at restored roughly 903×644 window: Atlas stacking put request list below viewport; scrolling the map area did not move it. Compact stacked scroll repair under development; do not claim full responsive acceptance until rebuilt and retested. Header controls also need visual spacing polish (not a release claim).


## Follow-up: stacked Prayer Atlas
Added one scroll surface for the stacked map and request list, preserving the independent list scroll on wide views. New synthetic 900×620 test sends a scroll event and requires the request-list header to become visible inside the viewport. `prayer_atlas_stacked_list_reachable_after_scroll` and existing `prayer_atlas_offline_map_workflow` both passed (2/2, 2.77s, 43 filtered). Combined native build and actual resized physical check pending. Restored v23 reader also remained readable with the Study panel at ~903×644. No merge/deploy.


## Physical Windows v24 recheck — PASS for reproduced Atlas clipping
Rebuilt executable SHA-256 `926623F203EA184217878717D86E2C101C20153FEBD15A55E1E1644E92A15EBE`, isolated fresh profile. Verified actual maximized map/request columns, then restored ~903×650 window to reproduce former failure. Wheel scroll over the stacked map now visibly moves the content, exposes `Prayer requests: 0` and `No matching requests`, and displays scrollbar. Restoring wide view retained both map and list. Build exit 0 and 2/2 focused tests passed. This passes the specifically reproduced Atlas overflow; very narrow physical resize, full day/night accessibility, fixture-dependent tests, full v24 suite after this scoped adjustment, and broader release gates remain open. No merge or deployment.


## Final combined v24 native suite
Exact latest test executable completed all 45 tests: **38 passed, 2 failed, 5 ignored** in 153.06s, exit 101 due to the unchanged unavailable hardlink and trusted canonical reference fixture tests. Both previously failing viewport/bookmark workflows and the new compact Atlas scroll test pass. The two fixture failures and five ignored gates remain explicit; no release approval or deployment.
