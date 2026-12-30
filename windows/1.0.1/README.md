# BibleDesk for Windows 1.0.1

This release snapshot contains the native source, pinned edition metadata, Inno Setup recipe and licenses. See notices/README.md for user instructions. Documents inside the original native tree may describe historical review builds.

The Windows x64 build uses MSVC and the Windows SDK, Rust 1.99.0, and the locked desktop dependencies. Set BIBLEDESK_RELEASE_VERSION to 1.0.1 and BIBLEDESK_NATIVE_WORK_DIR to the absolute native directory. From native/source/baseline/native-reader/desktop run

    cargo build --offline --locked --jobs 1 --release --features clean-distribution --bin bibledesk-desktop

The local Cargo cache is required. The verified WEB Classic selection is embedded. The four optional edition files are distributed in the installer. See evidence/payload-inputs.json for SHA-256 checksums of all supplemental packaging inputs. inno/BibleDesk.iss requires the source directory and exact executable and release manifest hashes. The installed manifest binds this native source commit separately from any hosted web commit.

No user library, credentials or build machine logs are included.
