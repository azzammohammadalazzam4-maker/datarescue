# Testing

## Runners

```sh
# Native (preferred)
cargo test --release

# Cross-target (works when the OS blocks unsigned executables)
cargo build --target wasm32-wasip1 -p dr_wasmcheck
node scripts/run-wasm-tests.mjs /path/to/dr_wasmcheck.wasm
```

`apps/wasmcheck` contains 26 checks covering the engines; the runner prints
`PASS`/`FAIL`/`SKIP` per check and exits non-zero on any failure. `core/tests/engines.rs`
holds 25 native integration tests with the same fixtures plus a temporary
directory sandbox.

## What is asserted

| Area | Assertions |
| --- | --- |
| Hash | SHA-256 of `""`, `"abc"`, the 448-bit and 896-bit FIPS vectors; CRC-32 of `123456789` = `0xCBF43926` |
| JSON | round-trip of nested documents, unicode escapes, malformed input returns an error with a position |
| Signatures | correct format for valid PDF/PNG/JPEG/ZIP/MP4/MP3/SQLite; unknown for random bytes |
| Validation | valid files validate; truncation and header damage are detected; JPEG requires EOI; PDF requires `%%EOF` |
| Carving | planted signatures are found at the right offsets, extracted byte-exactly; random data yields 0 candidates; MP3 needs ≥3 frames |
| Reconstruction | PDF xref rebuild re-validates; PNG CRC is recomputed; ZIP central directory is rebuilt; MP4/MP3 are trimmed to a valid extent |
| SQLite | header fields, page count, table discovery, header repair |
| Security | `safe_join` rejects traversal and reserved names; destination inside source is refused |
| DRA | identity hypothesis is selected for a valid file; a repair hypothesis is rejected when it contradicts a known SHA-256 |
| Integrity | manifest → mutate → drift detected → duplicates reported with reclaimable bytes |
| Backup | create → snapshot list → restore verifies bytes → prune keeps the requested count |
| Forensics | timeline is ordered and complete for a prepared directory |

## Reproducible dataset

```sh
python scripts/make_test_dataset.py test-data
```

Produces, with no network and no third-party packages:

```
test-data/
  valid/{document.pdf,image.png,photo.jpg,archive.zip,audio.mp3,clip.mp4,db.sqlite}
  damaged/{truncated.pdf,broken-crc.png,no-eof.jpg,zip-no-central.zip}
  mislabeled/{actually-png.jpg,actually-zip.pdf}
  noise/random.bin                (256 KiB of seeded random bytes)
  image/planted.img               (3 signatures between random blocks)
  image/unallocated.img           (contiguous "deleted" payload)
  expected.json                   (names, offsets, lengths, hashes)
  README.txt
```

`expected.json` is generated from the bytes that were written, so the tests
compare against ground truth rather than against the tool's own output.

## Reading the output

- `PASS` — the assertion ran and held.
- `FAIL` — the assertion ran and did not hold; the runner exits non-zero.
- `SKIP` — the check could not run in this environment (currently: Node's WASI
  has no `fd_readdir`). A skip is never reported as a pass.
