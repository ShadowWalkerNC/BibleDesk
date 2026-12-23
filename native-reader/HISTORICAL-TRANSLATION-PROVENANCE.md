# Historical bundled translation provenance: exact source replay

Historical converter source evidence. This establishes reproducibility, not official publisher edition identity or rights review.

## Historical evidence
Original ingestion script at https://github.com/ShadowWalkerNC/BibleDesk/blob/36772b60bb5856b32a930f5ae31c661d94b0fb05/scripts/ingest-bible-data.ts (Git blob 43350ebd3d2e25c349438016577358fd752527ee; commit 2026-08-19 12:45:02 UTC). GitHub connector repository history puts the latest pre-ingestion ASV candidate at 2026-07-10T17:07:06Z and the WEB candidate at 2025-11-24T20:08:46Z. Both candidates were independently verified by exact deterministic replay, not merely selected by date.

| Translation | Verified upstream revision | Raw input identity | Replayed output Git blob | UTF-8 bytes | Slots/nonblank |
|---|---|---|---|---:|---:|
| ASV | https://github.com/scrollmapper/bible_databases/commit/e1b254cef86d0e65b1a5d1a94b8b112d0f296a2c | formats/json/ASV.json; blob 68dc440406659661ed5cdc26b4971546ee12127d, 8,401,279 bytes | 5f4dfa843e4064c506c3449a233e83673eb7ff35 | 6,441,166 | 31,102/31,086 |
| WEB | https://github.com/TehShrike/world-english-bible/commit/68669ba3be9719ae4d1135b19d9e0b6587b7c356 | 66 original per-book JSON files, listed below | 17668f23c5b408f239f23ea88610ad0fa1504328 | 6,302,825 | 31,103/31,098 |

ASV source was reconstructed in 22 bounded line chunks (130,688 lines); the reconstructed raw Git blob matched upstream exactly, including no trailing newline. The replay used canonical book matching/aliases, existing chapter/verse numbers and fallback indices, trim(), and JSON.stringify() property order. WEB replay selected paragraph text, verse and line text, concatenated then trimmed per verse, sorted chapters and verses by numeric key, restored canonical labels and JSON.stringify() field ordering. Both reproduced the exact known local bundled Git blob (SHA1 over Git blob header + UTF-8 content); SHA1 implementation checked against standard abc vector. This establishes reproducible upstream content and conversion revision, not exclusive proof that this was the only historical commit with identical content.

The source repository is a conversion repository, not automatically the authoritative eBible release. Exact official WEB edition identity, fidelity to publisher text (the converter dropped non-selected items and trimmed segments), and redistribution status remain distinct unresolved gates. ASV 1901's known public-domain status still should be documented independently of exact converter provenance. The native source catalog distinguishes verified converter revisions from unresolved official edition identity and rights.

## WEB input blob IDs and reconstructed slots
All paths json/[book].json at the verified upstream revision.

| Book | Upstream Git blob | Slots |
|---|---|---:|
| genesis | f2367d08a90469c2e6287cb4a5bff8b3a2939b24 | 1533 |
| exodus | 7e8cd80c6adb4f82005c3c6a5f8c0e362ea1f265 | 1213 |
| leviticus | 9a88b7aeb7f4d88c88480156d63817a5d99f98b0 | 859 |
| numbers | 78a5f08d8fcf049ed415b784e9b722b492f0fe89 | 1288 |
| deuteronomy | eab9c5c8ae0a13432f99f12b971b2fa4d9d0aa27 | 959 |
| joshua | 2a7e5391507e10e85b96c929e245806e80a42edc | 658 |
| judges | 20631519ff4803c0a64fe3c6c2f6046d5d80a64b | 618 |
| ruth | e23d034e3140a9d4930e3a7ff155818c35dac63f | 85 |
| 1samuel | 39af9ed4e2cdf2aecae650a0d4e2743e68482be9 | 810 |
| 2samuel | a7a76c3a10f9d16f54c4c21cf7169c5e081eb6bf | 695 |
| 1kings | 268f7b57b8f5d4ba037af3285c33e2f398da65a2 | 816 |
| 2kings | ea6ab66ce9335cf43a716c18715d4cda18012af1 | 719 |
| 1chronicles | 53091cb397ab31b4777afb8a542777f6ef5d128a | 942 |
| 2chronicles | 4454352fae50fa6f2cf364deb4f1b5a5028cac3f | 822 |
| ezra | 5aae407c1839896b3d11113f2ee6ac457bb118d5 | 280 |
| nehemiah | fdc771bdaf3ff0bd3ba57b82c58c20c0eb8676f8 | 406 |
| esther | 72ce2a81ca423192823a97153aaf48b5da637680 | 167 |
| job | 0a239ffaa4b718b914286660950ccccdf6803981 | 1070 |
| psalms | 8a1d07b0071521d40be56fe007e3215a3ab874de | 2461 |
| proverbs | 7106a02e551054a9a0594878407c860fa0ef4e36 | 915 |
| ecclesiastes | dbe718d7338335b7df3f3c0600eed54bc678e265 | 222 |
| songofsolomon | e8f81bcd8a28d8f42afa24ed911e8d8ed0d9537d | 117 |
| isaiah | 0fedcefcd287df0ab1784c14cd625ace55be9491 | 1292 |
| jeremiah | 44a544f26233cb34949bb3e578f085f1f2ab118a | 1364 |
| lamentations | 1f1735113cc6a89a15221539c7c7d10c4a838ee6 | 154 |
| ezekiel | 29b67fdc8a1d4695f5747619dd344f28d8f4e9ae | 1273 |
| daniel | c3c4dea46f9e19551798fbe9a551d4078eae651b | 357 |
| hosea | f713089b16f2e8fa8ab1a6d6778f0d6df382a56c | 197 |
| joel | 834cb91dfefcd23ca31df3b732716fc40dee6da4 | 73 |
| amos | e08bd938f3bb6f49199e3482bde7fd8dd4c705f7 | 146 |
| obadiah | e9b71d4432dfd0a2c46d5681525c75ffa11a4570 | 21 |
| jonah | 5838cb8fc8d87c472758a99ae4ef208008146ceb | 48 |
| micah | df2725879b70e0df753382e3676c541e27b8a2a6 | 105 |
| nahum | d283137b73fe8fe6d2382bd297b5d1a92db451a4 | 47 |
| habakkuk | 85e31178f1dc41cedb150cb262014739688700af | 56 |
| zephaniah | 86b6da194f25cbdec2919cfd6e26969814ac9680 | 53 |
| haggai | 291fbe8b751916a9508df65637efacc0daf9f004 | 38 |
| zechariah | c112e24675cdb29a55a0353a189e6ebb9b0a3b4b | 211 |
| malachi | 2e8484a0720c3a31c3f16515093ccd6449f132bd | 55 |
| matthew | fa326e925a80e2936cb44588bbec41f90f0a3a57 | 1071 |
| mark | 6d9b6519d403f5f296d55cc3a0a7fc8bfd171958 | 678 |
| luke | 73008dfb34c47d6091618eed7ad2d36a6b39a178 | 1151 |
| john | ecba8f6899b5f43261e0388172e934208636bca4 | 879 |
| acts | b66297cdb8ea3612e8192044fa1fd6557de3758d | 1007 |
| romans | df98d6a5c109728aeef48a789d06bf9c539215a1 | 434 |
| 1corinthians | be6d04c3d28b8f7a0b76a5876fcc88064c7a7fab | 437 |
| 2corinthians | a3884fe48513e960be37736438305531fab79bed | 257 |
| galatians | bc182b0ca71454762345d1c10e087f138fe532e3 | 149 |
| ephesians | 64455e8229d7cd7b4973ab8bb586da5a47d5eee8 | 155 |
| philippians | 79b12c600751babc4ddd9beaac30fa357581063a | 104 |
| colossians | d7dd5120a05fd6946bbecd3b6b51e63c927450a4 | 95 |
| 1thessalonians | 5100f612bf643dd2e8c3a90e2fdea317026ef9de | 89 |
| 2thessalonians | de640982260748077dc5ff59d1ae02d0f617a909 | 47 |
| 1timothy | 9d13d199f27a1a4bb55dca2279a2117269a9fefd | 113 |
| 2timothy | 512c5c257e1e38c65d45ad6e8c7214bb8d2f4474 | 83 |
| titus | 638486fe6cb34b20de33c19b32f157f9a0f0f254 | 46 |
| philemon | 808bdc4c3020b6f8452aab30c9414d6e276ecbcf | 25 |
| hebrews | 9909af8cf56779770f647071e27d134174199c8d | 303 |
| james | de480a10eee6eaffae6ec53a85d8c4505cc603f5 | 108 |
| 1peter | f5892f37fd93cc6fb88d1289823c20217ff8c290 | 105 |
| 2peter | fddf6b356d5cd44f52eb4a4935d6372f3956ab45 | 61 |
| 1john | 2c43a0ddd2f6d0891dd8c7b998057b8a73b65b0c | 105 |
| 2john | 41a3d5bab2694901ee98b18a8a5470837aaf2eff | 13 |
| 3john | 137f64c7c8d5a72c261355362872302498aa455c | 14 |
| jude | 3fe3f382bfdadad22bd35882ddf5afc6839a7e03 | 25 |
| revelation | 5df546142b69cff2b2d582b593bffff02c646e7d | 404 |
