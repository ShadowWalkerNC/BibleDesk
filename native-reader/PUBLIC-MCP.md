# Public BibleDesk MCP stdio candidate

Run the existing bibledesk-query executable with one argument: mcp-stdio. It supports the documented public query operations only. No private profile, local Church token, arbitrary paths, command execution, external network or writes. The same query implementation backs CLI and MCP. One JSON-RPC message per UTF-8 line; input frames capped at 16 KiB, oversized lines drained, incomplete final frames discarded at EOF. Only the six listed read-only tools and their named arguments are accepted. Calls execute serially with at least 50ms spacing before execution; no server-initiated requests.

Targeted protocol support: legacy 2025-11-25 initialization and modern 2026-07-28 discovery/per-request metadata. Public tools only. Modern requests carry version and client capabilities on each call; legacy requests require the initialize/initialized handshake. Malformed requests retain valid request IDs, or omit IDs when none can be read. Cancellation of an in-flight synchronous query is not implemented; use bounded client timeouts and terminate the isolated process if necessary. Full protocol conformance and client SDK interoperability are not claimed.

Official protocol references:
- https://modelcontextprotocol.io/specification/2025-11-25/basic/lifecycle
- https://modelcontextprotocol.io/specification/2026-07-28/basic
- https://modelcontextprotocol.io/specification/2026-07-28/basic/versioning
- https://modelcontextprotocol.io/specification/2026-07-28/server/discover
- https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/stdio
- https://modelcontextprotocol.io/specification/2026-07-28/server/tools

No automatic setup in Codex or Muse, no new credential or permission grants. Connect only after reviewing the explicit executable and argument. Test fresh legacy and modern client sessions and negative requests, stdout framing, exit on EOF; no private operations. This source candidate does not claim protocol completion yet.

For an isolated process smoke check after building, run `python tests/mcp_stdio_smoke.py <path-to-bibledesk-query.exe>` from `native-reader/desktop`. It launches the exact supplied binary as a child process with fictional fixtures; no Codex/Muse configuration changes or network access.
