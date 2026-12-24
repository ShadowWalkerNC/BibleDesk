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