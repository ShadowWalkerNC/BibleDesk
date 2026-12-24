"""Actual launcher subprocess QA with only synthetic executable and profile fixtures."""
import hashlib, json, os, shutil, socket, subprocess, sys, tempfile, time
from pathlib import Path

PORT = 45819
SCHEMA = "bibledesk.review-launch.v1"
PROFILE = "BibleDesk Native Local Review"


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest().upper()


def blocker():
    s = socket.socket()
    try:
        if os.name == "nt":
            s.setsockopt(socket.SOL_SOCKET, socket.SO_EXCLUSIVEADDRUSE, 1)
        s.bind(("127.0.0.1", PORT))
        s.listen(1)
        return s
    except OSError:
        s.close()
        raise


def port_free():
    # Only test bind availability, never contact any stranger on this port.
    with blocker():
        pass


def main():
    if len(sys.argv) != 2:
        raise SystemExit("Usage: python review_launcher_smoke.py PATH_TO_VERIFIED_LAUNCHER")
    launcher = Path(sys.argv[1]).resolve(strict=True)
    assert launcher.is_file()
    rustc = shutil.which("rustc")
    assert rustc, "The installed Rust compiler is required for synthetic fixtures."
    port_free()  # fail without touching an unrelated process
    checks = []
    with tempfile.TemporaryDirectory(prefix="bibledesk-launcher-smoke-") as temp:
        root = Path(temp).resolve(strict=True)
        assert root.parent == Path(tempfile.gettempdir()).resolve(strict=True)
        fixture = root / "fixture.exe"
        subprocess.run([rustc, "--edition=2021", str(Path(__file__).with_name("review_launcher_fixture.rs")), "-o", str(fixture)], check=True, timeout=90)

        def package(label, mode=None, manifest=True, invalid_hash=False, broken_client=False, missing_host=False):
            d = root / label; d.mkdir()
            pack = d / "package"; pack.mkdir()
            local = d / "fictional-localappdata"; local.mkdir()
            x = pack / "bibledesk-review-launcher.exe"; shutil.copy2(launcher, x)
            assert digest(x) == digest(launcher)
            client = pack / "BibleDesk.exe"
            if broken_client: client.write_bytes(b"Not an executable: synthetic failure")
            else: shutil.copy2(fixture, client)
            host_dir = pack / "ChurchService"; host_dir.mkdir()
            host = host_dir / "bibledesk-church-server.exe"
            if not missing_host: shutil.copy2(fixture, host)
            if mode: (pack / "fixture-mode.txt").write_text(mode, encoding="ascii")
            manifest_data = {"schema": SCHEMA, "client_sha256": "0" * 64 if invalid_hash else digest(client), "service_sha256": digest(fixture)}
            if manifest: (pack / "review-launch.json").write_text(json.dumps(manifest_data), encoding="utf-8")
            return x, local

        def start(x, local, expected_exit=0, expected_text=None, timeout=40):
            env = {k: v for k, v in os.environ.items() if k.upper() in {"SYSTEMROOT", "WINDIR", "PATH", "COMSPEC", "PATHEXT", "SYSTEMDRIVE"}}
            env.update({"LOCALAPPDATA": str(local), "BIBLEDESK_TEST_AMBIENT_SECRET": "synthetic-should-not-reach-child"})
            begin = time.monotonic()
            proc = subprocess.run([str(x), "--diagnostic"], env=env, cwd=x.parent, input=b"", capture_output=True, timeout=timeout,
                                  creationflags=subprocess.CREATE_NO_WINDOW if os.name == "nt" else 0)
            elapsed = time.monotonic() - begin
            assert proc.returncode == expected_exit, f"{x.parent.parent.name}: unexpected exit {proc.returncode}, stderr={proc.stderr!r}"
            if expected_text: assert expected_text.encode() in proc.stderr, f"{x.parent.parent.name}: expected diagnostic not found: {proc.stderr!r}"
            assert b"synthetic-should-not-reach-child" not in proc.stdout + proc.stderr
            return round(elapsed, 3)

        def record(name, elapsed):
            checks.append({"name": name, "status": "PASS", "elapsed_seconds": elapsed})

        x, local = package("missing-manifest", manifest=False)
        record("missing manifest rejected before profile creation", start(x, local, 1, "manifest is missing"))
        assert not any(local.iterdir()); port_free()

        x, local = package("missing-host", missing_host=True)
        record("missing sibling rejected before profile creation", start(x, local, 1, "Church service is missing"))
        assert not any(local.iterdir()); port_free()

        x, local = package("hash-mismatch", invalid_hash=True)
        record("hash mismatch rejected before profile creation", start(x, local, 1, "does not match the review manifest"))
        assert not any(local.iterdir()); port_free()

        x, local = package("occupied-port")
        with blocker() as owned_blocker:
            record("occupied loopback not attached or stopped", start(x, local, 1, "Nothing was attached to or stopped"))
            assert not any(local.iterdir())
            # This is our own blocker: verify that its listener survived.
            with socket.create_connection(("127.0.0.1", PORT), timeout=2):
                conn, _ = owned_blocker.accept(); conn.close()
        port_free()

        x, local = package("wrong-readiness", mode="bad-ready")
        record("owned server wrong readiness terminated", start(x, local, 1, "did not confirm its own loopback bind"))
        assert (local / PROFILE / "church-review.sqlite").read_text() == "1"
        assert not (local / PROFILE / "reader-localappdata" / "BibleDesk Review" / "qa-reader.txt").exists(); port_free()

        x, local = package("readiness-timeout", mode="no-ready")
        elapsed = start(x, local, 1, "did not report readiness in time", timeout=35)
        assert elapsed >= 19 and elapsed < 35
        record("bounded owned server readiness timeout and cleanup", elapsed); port_free()

        x, local = package("client-spawn-failure", broken_client=True)
        record("client launch error cleans up owned service", start(x, local, 1, "Could not open the verified BibleDesk reader"))
        assert (local / PROFILE / "church-review.sqlite").read_text() == "1"; port_free()

        x, local = package("restart")
        profile = local / PROFILE
        db = profile / "church-review.sqlite"
        reader = profile / "reader-localappdata" / "BibleDesk Review" / "qa-reader.txt"
        record("first launch and normal close with owned server cleanup", start(x, local)); port_free()
        assert db.read_text() == reader.read_text() == "1"
        record("stable review profile restart retention", start(x, local)); port_free()
        assert db.read_text() == reader.read_text() == "2"
        assert {p.name for p in local.iterdir()} == {PROFILE}, "unexpected profile path"

        x, local = package("host-death", mode="host-exit")
        record("owned host death warns, reader saves and exits normally", start(x, local, 1, "owned local Church service stopped")); port_free()
        assert (local / PROFILE / "reader-localappdata" / "BibleDesk Review" / "qa-reader.txt").read_text() == "1"

    print(json.dumps({"schema": "bibledesk.review-launcher-smoke.v1", "artifact_sha256": digest(launcher), "checks": checks, "passed": len(checks), "failed": 0,
                      "limitations": ["Synthetic fixture process and marker data only", "Rendered real reader and Church service acceptance remains separate"]}, indent=2))


if __name__ == "__main__":
    main()
