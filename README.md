# BibleDesk — local-first Scripture reading and study

BibleDesk is an open-source Bible reading and study project. Its direction is a native Rust reader with a shared, source-backed study engine and an optional Church server. The goal is to make reading and studying Scripture accessible without an account, with attributed sources rather than generated theological interpretations.

## Project status

**Native development and private review. A public native release is not yet available.**

Windows reader candidates are being reviewed for offline reading, search, original-language context, related references, personal notes and library tools. Handheld input and optional local Church services are under development and testing. These candidates are not public installers or production services.

The current default branch contains the earlier Next.js web/PWA implementation. Its historical AI-assisted research, provider-key flows, REST/SDK interfaces, translation bundle and archived mobile/TV shells are legacy features, not promises for the new product. The deployed legacy website and the native direction have not yet been reconciled.

## Product direction

- A clean reader first; optional guided learning and advanced study.
- Contextual Hebrew and Greek source evidence, not automatic English-word alignment.
- Related Scripture and attributed reference works, with provenance and clear limits.
- Private offline notes, bookmarks, highlights and reading progress.
- Optional Church server for membership, leader-published content and scoped community features.
- Read-only, source-backed CLI and Model Context Protocol (MCP) tools. Public API access and distribution remain subject to security and source-rights review.
- Adaptable web, mobile and presentation-focused TV experiences following core acceptance; these are not current native releases.

## Development and contributions

Keep the existing web implementation distinct from the native integration work. Changes should include focused tests, reproducible evidence, and appropriate user acceptance. Do not commit personal information, credentials, private test records or restricted source material.

The existing [architecture](ARCHITECTURE.md), [deployment](DEPLOYMENT.md) and [roadmap](TODO.md) documents describe the earlier web stack. They are retained as historical references until updated native documentation is reviewed.

## License and data

The repository's [MIT license](LICENSE) applies to its code. Translation, lexicon, cross-reference and other reference material have separate rights and attribution requirements. A code license does not automatically permit public redistribution of content or serving it through an API.

No public native installer or new hosted Church service is announced by this README.
