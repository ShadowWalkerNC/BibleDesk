# BibleDesk one-click native local review launcher

This is a local review tool, **not production or a network deployment**. It starts the exact Church service bundled with the selected BibleDesk reader, waits for that owned service to bind `127.0.0.1:45819`, opens the visible reader, and stops only its own service when the reader exits. It deliberately does not start or attach to a pre-existing host. No firewall changes, account bootstrap, automatic login, credential changes, or personal profile import.

## Package layout

Place the built launcher alongside the verified reader and service:

```text
Review package/
  bibledesk-review-launcher.exe
  BibleDesk.exe
  review-launch.json
  ChurchService/
    bibledesk-church-server.exe
```

The packager must generate `review-launch.json` from the exact two executable SHA-256 hashes (64 hexadecimal characters), for example the manifest fields below. Replace both placeholders with measured hashes; a placeholder, stale hash, mismatched executable, linked sibling or unexpected manifest field is rejected. This is an integrity comparison against the trusted local package manifest, **not a signature or protection against someone who can replace both the executables and manifest**. The launcher accepts no executable paths or port from the manifest.

```json
{
  "schema": "bibledesk.review-launch.v1",
  "client_sha256": "<verified BibleDesk.exe SHA-256>",
  "service_sha256": "<verified ChurchService/bibledesk-church-server.exe SHA-256>"
}
```

Open `bibledesk-review-launcher.exe` (or a shortcut to this exact reviewed package). For troubleshooting from a terminal, add `--diagnostic`; it performs the same launch and safety checks but sends errors to stderr instead of a GUI dialog. No special privileges are needed. The service is launched without a console on Windows. Readiness requires the owned child to print the expected line after binding, within 20 seconds. The launcher does not probe a stranger's HTTP endpoint. An occupied port or competing review launcher is an explicit error; close the other process yourself, never kill it automatically.

## Separate persistent review data

The stable directory under the launching user's `LOCALAPPDATA` is `BibleDesk Native Local Review`:

- `reader-localappdata/BibleDesk Review/` is the reader's dedicated, persistent review profile. The existing personal reader profile is not opened or imported by the launcher.
- `church-review.sqlite` is separate local Church review data that persists across normal restarts.
- `runtime-temp/` is the dedicated child temporary directory. A standard OS file lock (`launcher.lock`) prevents concurrent launchers from using this same review root. The lock releases on process termination; the file remaining on disk is not a stale lock.

The launcher rejects direct linked/reparse paths at its package and review data boundaries. Child processes receive a limited OS environment with the review paths explicitly set; existing user credentials or app settings are not passed intentionally. Use fictional local-review accounts only. Register in the application first. Close the review launcher before a trusted local operator runs the separate existing bootstrap command, if a fictional church must be provisioned; this is never run automatically:

```powershell
& ".\ChurchService\bibledesk-church-server.exe" bootstrap "$env:LOCALAPPDATA\BibleDesk Native Local Review\church-review.sqlite" "<registered local username>" "<fictional church name>"
```

Run that command only from the verified review package, against its review database. The launcher itself creates no account or church.

## Shutdown and recovery

Normal reader close terminates and waits for the launcher-owned service process, preserving the review files. The existing service has no graceful shutdown IPC, so the launcher uses the owned process handle, not a PID search or broad process kill. It performs no automatic reconnect or restart. If the owned service dies while the reader is open, the launcher advises the user to save reader work, close the reader, and relaunch; it does not force-close the reader or accept another service that happens to bind the port. The current reader does not independently authenticate the server PID while running; do not reconnect after the warning. This is a local review boundary, not a hardened service manager.

## Focused checks

From `native-reader/desktop`, build only this target with `cargo build --locked --offline --bin bibledesk-review-launcher`. The launcher unit tests cover package manifest/invalid bytes, occupied loopback port, dedicated profile and OS lock release. The portable test harness `python tests/review_launcher_smoke.py <path-to-launcher.exe>` compiles a small synthetic fixture with the installed Rust compiler and starts isolated copies of the exact supplied launcher. It exercises hash rejection, missing manifest, locked port, owned-service startup failure/timeout, client start failure, persistence and cleanup across two starts, and a service-death warning with reader work retained. It uses fictional marker files and never opens personal data. If port 45819 is already occupied by an unrelated process, the harness must stop without contacting or stopping it. Actual rendered review of the real packaged client/service is a separate gate before creating/updating any desktop shortcut.
