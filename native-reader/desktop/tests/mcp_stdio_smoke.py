"""Isolated stdio wire smoke test for the exact supplied BibleDesk query executable.

No external SDK or network dependency. Run with a known candidate executable.
"""
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time

LEGACY = "2025-11-25"
MODERN = "2026-07-28"
VERSION = "io.modelcontextprotocol/protocolVersion"
CAPABILITIES = "io.modelcontextprotocol/clientCapabilities"
CLIENT_INFO = "io.modelcontextprotocol/clientInfo"
SERVER_INFO = "io.modelcontextprotocol/serverInfo"
MAX_FRAME = 16 * 1024
TOOLS = ["bibledesk_editions", "bibledesk_verse", "bibledesk_search", "bibledesk_word_source", "bibledesk_lexicon", "bibledesk_occurrences"]


def request(id_, method, params=None):
    r = {"jsonrpc": "2.0", "id": id_, "method": method}
    if params is not None:
        r["params"] = params
    return r


def notify(method, params=None):
    r = {"jsonrpc": "2.0", "method": method}
    if params is not None:
        r["params"] = params
    return r


def modern_meta(**extra):
    return {VERSION: MODERN, CAPABILITIES: {}, CLIENT_INFO: {"name": "wire-qa", "version": "1"}, **extra}


def wire(r, ending=b"\n"):
    return json.dumps(r, ensure_ascii=False, separators=(",", ":")).encode("utf-8") + ending


def check_id(response, id_):
    assert response.get("jsonrpc") == "2.0"
    if id_ is None:
        # Both supported MCP schemas permit an absent ID for malformed frames.
        assert "id" not in response, "unreadable ID must be omitted"
    else:
        actual = response["id"]
        assert type(actual) is type(id_) and actual == id_, "ID correlation mismatch"


def error(id_, code, extra=None):
    def check(response):
        check_id(response, id_)
        assert "result" not in response and response["error"]["code"] == code
        assert isinstance(response["error"]["message"], str)
        if extra:
            extra(response["error"])
    return check


def success(id_, check_result, modern=False):
    def check(response):
        check_id(response, id_)
        assert "error" not in response
        result = response["result"]
        assert isinstance(result, dict)
        if modern:
            assert result["resultType"] == "complete"
            assert result["_meta"][SERVER_INFO]["name"] == "bibledesk-public-query"
        else:
            assert "resultType" not in result
        check_result(result)
    return check


def check_init(result):
    assert result["protocolVersion"] == LEGACY
    assert result["serverInfo"]["name"] == "bibledesk-public-query"
    assert result["capabilities"] == {"tools": {"listChanged": False}}


def check_discover(result):
    assert result["supportedVersions"] == [MODERN, LEGACY]
    assert result["capabilities"] == {"tools": {"listChanged": False}}
    assert result["cacheScope"] == "public" and result["ttlMs"] == 300000


def check_list(result):
    tools = result["tools"]
    assert [t["name"] for t in tools] == TOOLS
    for t in tools:
        assert t["annotations"] == {"readOnlyHint": True, "destructiveHint": False, "idempotentHint": True, "openWorldHint": False}
        s = t["inputSchema"]
        assert s["type"] == "object" and s["additionalProperties"] is False
        assert set(s["required"]) == set(s["properties"])
    if "resultType" in result:
        assert result["cacheScope"] == "public" and result["ttlMs"] == 300000


def tool_data(check_data, expected_error=None):
    def check(result):
        data = result["structuredContent"]
        assert result["content"] == [{"type": "text", "text": result["content"][0]["text"]}]
        assert json.loads(result["content"][0]["text"]) == data
        assert data["schema"] == "bibledesk.public-query.v1"
        if expected_error:
            assert result["isError"] is True and data["ok"] is False
            assert data["error"]["code"] == expected_error
        else:
            assert result["isError"] is False and data["ok"] is True
            check_data(data["data"])
    return check


def editions(data):
    assert [x["id"] for x in data["editions"]] == ["ASV", "WEB"]
    assert all(len(x["sha256"]) == 64 and x["source_revision"] for x in data["editions"])


def verse(data):
    assert data["reference"]["verse"] == 16 and data["reference"]["edition"] == "ASV"
    assert "only begotten" in data["text"]


def search(data):
    assert len(data["results"]) == 50 and data["truncated"] is True and data["total"] > 50


def source(data):
    assert len(data["rows"]) <= 100 and any("H0430" in r["source_row"] for r in data["rows"])
    assert "STEPBible" in data["attribution"] and "not English-word alignment" in data["alignment"]


def lexicon(data):
    assert data["source_id"] == "G3056" and 0 < len(data["text"]) <= 4000
    assert "STEPBible" in data["attribution"]


def occurrences(data):
    assert 0 < len(data["results"]) <= 50 and data["source_id"] == "G3056"
    assert data["available_distinct_references"] >= len(data["results"])
    assert "not English-word alignment" in data["alignment"]


def unsupported_version(e):
    assert e["data"] == {"supported": [MODERN, LEGACY], "requested": "1900-01-01"}


def legacy_cases():
    def call(id_, name, args, check):
        r = request(id_, "tools/call", {"name": name, "arguments": args})
        return wire(r), success(id_, tool_data(check)), f"legacy {name}"
    return [
        (wire(request(1, "tools/list")), error(1, -32602), "legacy list before init rejected"),
        (wire(notify("notifications/initialized")), None, "early initialized notification silent"),
        (wire(request(2, "tools/list")), error(2, -32602), "early notification cannot unlock legacy"),
        (wire(request("init-legacy", "initialize", {"protocolVersion": LEGACY, "capabilities": {}, "clientInfo": {"name": "wire-qa", "version": "1"}})), success("init-legacy", check_init), "legacy initialize"),
        (wire(request(3, "tools/list")), error(3, -32602), "legacy list before initialized rejected"),
        (wire(notify("notifications/initialized", {"_meta": {}})), None, "legacy initialized with empty metadata silent"),
        (wire(request(-1, "ping")), success(-1, lambda r: None), "legacy ping"),
        (wire(request(4, "tools/list")), success(4, check_list), "legacy tools list"),
        call(5, "bibledesk_editions", {}, editions),
        call("verse-\u03b1", "bibledesk_verse", {"edition": "ASV", "reference": "John 3:16"}, verse),
        call(6, "bibledesk_search", {"edition": "WEB", "words": "the"}, search),
        (wire(request(7, "tools/call", {"name": "export_notes", "arguments": {"path": "synthetic-sentinel.txt"}})), error(7, -32602), "legacy private tool rejected"),
        (wire(request(8, "tools/call", {"name": "bibledesk_verse", "arguments": {"edition": "ASV", "reference": 1}})), error(8, -32602), "legacy nonstring argument rejected"),
        (wire(request(9, "tools/call", {"name": "bibledesk_editions", "path": "synthetic-sentinel.txt"})), error(9, -32602), "legacy unknown tool parameter rejected"),
        (wire(request(10, "tools/list", {"_meta": {CAPABILITIES: {}}})), error(10, -32602), "partial modern metadata not treated as legacy"),
        (wire(notify("tools/call", {"name": "bibledesk_editions"})), None, "idless tool call ignored"),
        (wire(request(999, "tools/list"), b""), None, "unterminated final frame discarded"),
    ]


def modern_cases():
    def modern_request(id_, method, params=None):
        return request(id_, method, {"_meta": modern_meta(), **(params or {})})
    def call(id_, name, args, check, expected_error=None):
        return wire(modern_request(id_, "tools/call", {"name": name, "arguments": args})), success(id_, tool_data(check, expected_error), True), f"modern {name}" + (" rejected input" if expected_error else "")
    # Valid exactly-at-limit line; unknown extension metadata is ignored.
    padded = modern_request("exact-limit", "server/discover")
    padded["params"]["_meta"]["qa/padding"] = ""
    padding = MAX_FRAME - len(wire(padded, b""))
    assert padding > 0
    padded["params"]["_meta"]["qa/padding"] = "x" * padding
    assert len(wire(padded, b"")) == MAX_FRAME
    return [
        (wire(modern_request("discover", "server/discover")), success("discover", check_discover, True), "modern discovery without initialize"),
        (wire(modern_request(11, "tools/list")), success(11, check_list, True), "modern tools list"),
        call(12, "bibledesk_word_source", {"edition": "ASV", "reference": "Genesis 1:1"}, source),
        call(13, "bibledesk_lexicon", {"source_id": "G3056"}, lexicon),
        call(14, "bibledesk_occurrences", {"edition": "WEB", "source_id": "G3056"}, occurrences),
        (wire(request(15, "server/discover")), error(15, -32602), "modern missing metadata rejected"),
        (wire(request(16, "tools/list", {"_meta": {VERSION: MODERN}})), error(16, -32602), "modern missing capabilities rejected"),
        (wire(request(17, "tools/list", {"_meta": modern_meta(**{CLIENT_INFO: {}})})), error(17, -32602), "modern invalid optional client identity rejected"),
        (wire(request(18, "server/discover", {"_meta": modern_meta(**{VERSION: "1900-01-01"})})), error(18, -32022, unsupported_version), "unsupported modern version advertised"),
        (wire(modern_request(19, "resources/list")), error(19, -32601), "unadvertised modern resources rejected"),
        (wire(modern_request(20, "ping")), error(20, -32601), "removed modern ping rejected"),
        (wire(modern_request(21, "tools/call", {"name": "shell", "arguments": {}})), error(21, -32602), "modern shell/private tool rejected"),
        call(22, "bibledesk_verse", {"edition": "PRIVATE", "reference": "John 3:16"}, None, "unknown_edition"),
        (wire(modern_request(23, "tools/call", {"name": "bibledesk_editions", "arguments": []})), error(23, -32602), "modern invalid arguments shape rejected"),
        (wire(modern_request(24, "tools/call", {"name": "bibledesk_editions", "arguments": {"path": "synthetic-sentinel.txt"}})), error(24, -32602), "modern extra path argument rejected"),
        (wire(modern_request(25, "server/discover", {"path": "synthetic-sentinel.txt"})), error(25, -32602), "modern extra discovery parameter rejected"),
        (wire(request(26, "tools/list", {"_meta": []})), error(26, -32602), "nonobject metadata rejected"),
        (wire(request(27, "tools/list")), error(27, -32602), "modern no implicit previous metadata"),
        (wire({"jsonrpc": "bad", "id": "malformed", "method": "tools/list"}), error("malformed", -32600), "invalid JSON-RPC version retains valid ID"),
        (wire(request(False, "tools/list")), error(None, -32600), "boolean ID rejected and omitted"),
        (wire(request(None, "tools/list")), error(None, -32600), "null ID rejected and omitted"),
        (wire(request(1.5, "tools/list")), error(None, -32600), "fractional ID rejected and omitted"),
        (b'{"jsonrpc":\n', error(None, -32700), "malformed JSON rejected"),
        (wire([request(28, "tools/list")]), error(None, -32600), "batch not supported"),
        (wire(padded), success("exact-limit", check_discover, True), "exact 16 KiB input accepted"),
        (b"x" * (MAX_FRAME + 1) + b"\n", error(None, -32600), "oversize frame drained"),
        (wire(modern_request("after-oversize", "tools/list"), b"\r\n"), success("after-oversize", check_list, True), "CRLF request after oversize recovers"),
        (wire(notify("notifications/cancelled", {"requestId": "completed"})), None, "late cancellation notification silent"),
        (wire(modern_request(999, "tools/list"), b""), None, "modern EOF fragment discarded"),
    ]


def run_session(exe, cases, label):
    start = time.monotonic()
    with tempfile.TemporaryDirectory(prefix="bibledesk-mcp-wire-") as temp:
        cwd = Path(temp).resolve(strict=True)
        assert cwd.parent == Path(tempfile.gettempdir()).resolve(strict=True)
        sentinel = cwd / "synthetic-sentinel.txt"
        marker = b"SYNTHETIC ONLY: not a public Bible query source"
        sentinel.write_bytes(marker)
        profile = cwd / "fictional-profile"
        profile.mkdir()
        env = {k: v for k, v in os.environ.items() if k.upper() in {"SYSTEMROOT", "WINDIR", "PATH", "COMSPEC", "PATHEXT"}}
        env.update({k: str(profile) for k in ["LOCALAPPDATA", "APPDATA", "HOME", "USERPROFILE", "TEMP", "TMP"]})
        proc = subprocess.run([str(exe), "mcp-stdio"], input=b"".join(x[0] for x in cases), cwd=cwd, env=env,
                              capture_output=True, timeout=90, creationflags=subprocess.CREATE_NO_WINDOW if os.name == "nt" else 0)
        assert proc.returncode == 0, f"{label}: EOF did not exit cleanly (exit {proc.returncode})"
        assert proc.stdout.endswith(b"\n") and marker not in proc.stdout and marker not in proc.stderr
        lines = proc.stdout.splitlines()
        expected = [(check, title) for _, check, title in cases if check is not None]
        assert len(lines) == len(expected), f"{label}: expected {len(expected)} response frames, got {len(lines)}"
        for line, (check, title) in zip(lines, expected):
            try:
                check(json.loads(line.decode("utf-8")))
            except Exception as exc:
                raise AssertionError(f"{label}: {title} failed: {exc}") from exc
        assert sentinel.read_bytes() == marker and not any(profile.iterdir())
        assert {p.name for p in cwd.iterdir()} == {sentinel.name, profile.name}
        return {"session": label, "frames": len(cases), "responses": len(expected), "silent_frames": len(cases) - len(expected),
                "checks": [{"name": title, "status": "PASS"} for _, _, title in cases], "exit_code": proc.returncode,
                "clean_stdout_frames": True, "fictional_profile_untouched": True, "elapsed_seconds": round(time.monotonic() - start, 3)}


def main():
    if len(sys.argv) != 2:
        raise SystemExit("Usage: python mcp_stdio_smoke.py PATH_TO_BIBLE_DESK_QUERY_EXECUTABLE")
    exe = Path(sys.argv[1]).resolve(strict=True)
    assert exe.is_file()
    result = {"schema": "bibledesk.mcp-stdio-smoke.v1", "artifact_sha256": hashlib.sha256(exe.read_bytes()).hexdigest().upper(), "sessions": []}
    for label, cases in [("legacy", legacy_cases()), ("modern", modern_cases())]:
        result["sessions"].append(run_session(exe, cases, label))
    result["passed"] = sum(len(s["checks"]) for s in result["sessions"])
    result["failed"] = 0
    result["limitations"] = ["No independent MCP SDK interoperability or full protocol conformance claim", "In-flight cancellation not implemented; only late notification silence checked"]
    print(json.dumps(result, indent=2))


if __name__ == "__main__":
    main()
