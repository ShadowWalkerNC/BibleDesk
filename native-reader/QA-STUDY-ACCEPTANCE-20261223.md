# Study and church acceptance findings — proposed review work

Baseline: draft PR #9 at `7accf0d613d33393e292fa4a20731b574bc8b1f2`. Real disposable v21 review confirmed launch, verse jump, previous verse, text search/result click, private prayer create/save, and study panel toggle. The following gaps are **not proven working**.

## Findings and required acceptance
- Word study: selected word did not visibly expose Hebrew/Greek details in the tester viewport. Resolve viewport first; test real source-backed word/lemma details and linked passages. Distinguish unavailable alignment from unlinked words; never guess an exact alignment from a verse-level source.
- Translation library: second card was clipped; verify actual ASV→WEB switch, correct reference and restart. Add clear source and missing-version handling; test invalid references and chapter dropdown.
- Search: Enter for word query did not visibly activate search in the test, while keyboard focus/Space did. Treat as unconfirmed until reproducible. Validate keyboard, explicit search button and reference-jump distinction.
- Prayer: create/save seen; reopen, edit, status change, remove and restart require synthetic tests. No real request or personal data.
- Church: preview disabled, no role UI visible. Keep private offline reader usable without account; show clear scope and do not simulate connected membership. Separate authenticated server and actual owner/publisher/member/invite/revoke/tenant isolation tests required before enablement.

## Test-run constraints
The latest isolated combined desktop run reported 35 passed, 5 ignored fixture-dependent tests, two known environment/fixture failures (hardlink creation and local cross-reference file unavailable), and two UI expectation/control failures under investigation. Do not mark any unexecuted workflow as passed. The separate synthetic word-alignment candidate passed 16 direct Rust tests; real edition provenance/import and native rendering remain unverified. No real data or release.

## Focused repeat, isolated combined candidate
`clicking_english_word_opens_actual_study_panel_and_concordance` exited 0 (1/1, 24.53 seconds). This is a synthetic rendered-UI test, not independent live Hebrew/Greek alignment, translation switching or church acceptance.
