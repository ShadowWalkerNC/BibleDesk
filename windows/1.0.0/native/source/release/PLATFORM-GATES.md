# Private platform gate workflow — not dispatched

Existing public default branch did not contain `.github/workflows`. The earlier draft PR #46 contains `contributor-no-pack.yml`, pinned read-only sparse source checkout, Windows hosted contributor checks and no corpus. It is unmerged. This candidate does not duplicate or activate that automatic contributor workflow. It proposes a separate **manual-only** configuration for the actual remaining private Windows updater and unsigned iOS platform gates. Do not push this or register a runner until the owner's final release authorization.

## Dedicated runner prerequisites (no paid hosted CI)

- Use only an independently trusted, dedicated, disposable self-hosted QA runner with `bibledesk-private-qa` label and the expected OS labels. Never attach an ordinary user's desktop or run untrusted PR code. No user profiles, tokens, real records, keys, production services or other secrets on that runner. Network policy and source admission remain operator-controlled.
- Workflow is `workflow_dispatch` only, main ref and exact repository only, requires explicit `confirm_private_runner=true`, a platform choice, and independently approved SHA-256 of pre-staged source manifest. It has no checkout, secret, artifact upload, signing, deployment or repository mutation. Nothing executes on push or PR. Do not dispatch until the actual reviewed candidate and runner are ready; no hosted/paid resource enabled.
- The manifest contains exactly SHA-256 + two spaces + safe literal relative path per file. Copy only pinned regular files to a new runner-temp directory. Validate no held corpus, archive, binary, key, target cache or actual data. The approved manifest must be separately reviewed; the workflow cannot infer rights or prove independent approval from content alone.

## Windows source-only gate

Set `BIBLEDESK_QA_WINDOWS_READY` on the dedicated runner to an approved fresh source-only staging directory containing `SHA256SUMS.txt`, `source/` and pinned `church-server/` sibling files. Use the source manifest of the FINAL reviewed coherent candidate, not a stale desktop or GUI snapshot. Include the three exact original fictional TSV fixtures already verified in the source manifest. Do NOT stage translation or illustration packs, real libraries, profiles, production signing key, updater binaries or Setup installer.

Existing x64 MSVC Rust1.99-compatible toolchain and exact official locked cache must be present; no dependency download or installation by workflow, preserve 20 GiB free floor. It checks source-only desktop bins and four exact Windows updater tests (ADS refusal, durable receipt and stale/corrupt refusal, actual crash-reopen private rollback, explicit signed manifest/host preparation). Linux private tests passed upstream; this Windows runtime path is not yet compiled or executed. Real Authenticode/Ed25519 key custody, signed distribution manifest, true installed-to-installed update/rollback, branded final native binary, installer acceptance and owner visual testing are separate holds. No private fixture should become a public installer.

## macOS source-only gate

Set `BIBLEDESK_QA_IOS_READY` to a canonical absolute directory containing the reviewed 21-file iOS source directly plus its exact `SHA256SUMS.txt` (for the source ZIP, extract `source/` and place the reviewed manifest beside Package.swift). Use the current private iOS source manifest, not older 29/30-test snapshots. Existing Xcode/Swift and existing installed simulator required, no SDK/tool installation or Apple fee.

Set `BIBLEDESK_QA_IOS_SIMULATOR_UDID` to a real designated available simulator ID from this runner; the workflow verifies it before running simulator tests. It executes 31 pure Swift XCTest methods, unsigned generic iOS Simulator build, then designated simulator XCTest. No signing, TestFlight, IPA or App Store. Physical iPhone/iPad accessibility, rotation, Split View, restart and user final acceptance remain separate. No actual macOS execution yet.

The workflow is a private source candidate; static validation is not evidence of a configured runner or successful platform build. Final public release requires exact coherent device/server/website identity, lawful corpus hosting approval, actual owner acceptance and explicit public push approval.
