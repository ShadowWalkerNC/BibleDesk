# Offline search acceptance

The Windows debug harness ran headlessly against the full pinned STEP pack. No real reading profile was involved. The results below are one observed run, with no OS cache flushing and no visible window. These timings measure library operations inside fresh processes, not launch-to-paint time.

| Operation | Measured time | Result |
| --- | ---: | --- |
| First open of STEP metadata | 468.28 ms | 66 books |
| Full token row validation | 3.363 s | 447,743 rows |
| Load ASV | 1.760 s | 31,085 exact source number matches |
| Look up every ASV address | 157.36 ms | 31,086 addresses |
| First indexed all-word query, beginning God | 764.36 ms | 12 ASV matches |
| Warm query, light | 0.443 ms | ASV preview cap of 51 |
| Load WEB | 1.540 s | 31,094 exact source number matches |
| Look up every WEB address | 201.36 ms | 31,098 addresses |
| Indexed beginning God, shared metadata already loaded | 3.697 ms | 13 WEB matches |
| First open of lexicon search metadata in a separate process | 764.71 ms | 22,717 IDs |
| Brief lexicon word query after open | 0.358 ms | 17 entries |
| Read and check G3056 occurrence rows | 7.270 ms | 332 source records including variants |

The 10 desktop, 7 core and 1 CLI tests passed. The egui input harness opened the Greek logos result G3056, followed Mat.5.32#13=NKO, returned to Genesis 1:1 and recovered the filtered list. It also followed H0430G into Exodus 1:17 and G2316 into Acts 1:3. Desktop rendering was exercised at 540x650 and 1440x960. Physical rendering and RTL shaping were not tested.

Reproduce with cargo test --offline --locked -j 1 in native-reader, then cargo test --offline --locked --manifest-path desktop/Cargo.toml -j 1 -- --nocapture --test-threads=1. Run the resulting desktop test executable separately with --exact words::verified_corpus --nocapture and --exact words::resources::indexed_resources --nocapture for first-use measurements.

Local logs are target/acceptance-core.log, target/acceptance-desktop.log, target/acceptance-verified_corpus.log and target/acceptance-indexed_resources.log. The generated files are excluded from version control. Cargo copied incremental cache files when hard links were unavailable.
