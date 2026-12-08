# DATARESCUE

**Recover. Reconstruct. Verify. Protect.**

A local-first data recovery, reconstruction and integrity platform. Every engine
works on your own machine, opens its source read-only, writes recovered data to a
separate destination, and explains its findings instead of guessing.

```
┌──────────────────────────────────────────────────────────────────────┐
│  engines (Rust, zero third-party dependencies)                       │
│  01 storage   02 filesystem  03 recovery   04 corruption             │
│  05 reconstruct 06 database  07 integrity  08 backup                 │
│  09 intelligence 10 verification 11 forensics 12 reporting + DRA     │
└───────────────┬───────────────────────────────┬──────────────────────┘
                │                               │
        datarescue (CLI)                datarescue serve
                │                               │
                └──────────► local HTTP API ◄────┘
                                    │
                        React + TypeScript desktop UI
```

## What is real in this build

| Capability | Status | Evidence |
| --- | --- | --- |
| Volume discovery, partition/FS identification, optional SMART health | working | Win32 FFI (`GetLogicalDrives`, `GetVolumeInformationW`, `GetDiskFreeSpaceExW`), `smartctl` probe |
| Read-only imaging with SHA-256 proof | working | `datarescue image`, streaming copy + hash |
| NTFS / FAT32 / exFAT / ext2-4 boot-sector analysis with diagnostics | working | parsed fields, cross-checks, findings |
| Deleted-entry recovery: NTFS `$MFT` records, FAT/exFAT directory entries, ext inodes | working | real structure parsing, runlist/extent extraction |
| Signature carving: PDF, PNG, JPEG, ZIP/DOCX, MP4, MP3, SQLite (+opt-in text) | working | content-based identification, extent measured from structures |
| Structural validation per format | working | chunk/segment/box/page/CRC/FEC checks |
| Corruption detection with evidence | working | zero-region, truncation, internal contradictions |
| Reconstruction: PDF xref rebuild, PNG chunk repair + CRC, JPEG close, ZIP central directory, MP4 box trim, MP3 frame trim, SQLite header repair | working | see `core/src/reconstruct.rs` |
| SQLite page/record recovery, orphan pages, CSV/SQL export | working | b-tree walk, serial-type decoding, overflow chains |
| SHA-256 integrity manifests, drift, duplicates | working | full-content hashing |
| Incremental versioned backup with verified restore and explicit prune | working | change detection by hash, per-object verification |
| DRA (Data Reconstruction Analysis) | working (research) | multi-hypothesis scoring with acceptance/rejection evidence |
| Verification classification | working | Verified / Partially recovered / Unverified / Failed |
| Forensics timeline + evidence bundle with chain of custody | working | read-only, hashes before/after copy |
| Reports: HTML (Arabic RTL), JSON, PDF | working | self-contained HTML, minimal PDF writer |
| Desktop UI: 7 screens, guided 3-step recovery, dark/light, Arabic RTL + English LTR | working | React + TypeScript, served by the engine on loopback |
| CLI with 11+ commands, help, exit codes | working | `datarescue help` |

Not implemented, and reported as such by the product rather than faked: APFS,
ReFS, HFS+, BitLocker/LUKS decryption, physical hardware repair, MP4 index
regeneration, deflate decompression inside ZIP salvage, and Tauri packaging
(see `documentation/LIMITATIONS.md`).

## Author

Built and maintained by **محمد حسام العزام (Muhammad Husam Al-Azzam)** — PSHE Studio.

Released under the MIT License (see [LICENSE](LICENSE)).

## Requirements

- **Rust** 1.75+ (`rustup`), MSVC or GNU toolchain on Windows.
- **Node** 20+ only if you want to rebuild the UI (a built bundle ships in
  `apps/desktop/dist`).
- No network access and no account are needed at runtime.

## Quick start

```sh
cd DATARESCUE
cargo build --release            # builds the engine and the CLI
cargo run --release -p datarescue -- version
```

Windows (Git Bash / PowerShell) launcher that builds on first run:

```bat
datarescue.cmd version
datarescue.cmd devices
datarescue.cmd serve
```

Then open <http://127.0.0.1:8787> for the desktop UI (it serves
`apps/desktop/dist`).

To review the interface without starting the engine, run the demo API and the
preview server together — the screens fill from fixtures, so this proves the UI
works, not that recovery works:

```sh
node scripts/demo-api.mjs 8787
node scripts/preview.mjs apps/desktop/dist   # http://127.0.0.1:5175
```

## Typical safe workflow

```sh
# 1. Never work on a failing device directly: image it first.
datarescue image \\.\D: --to D:\cases\usb-01.img

# 2. Identify the geometry and structural damage.
datarescue analyze D:\cases\usb-01.img

# 3. Find what is recoverable (filesystem entries + carved signatures).
datarescue scan D:\cases\usb-01.img --output D:\cases\usb-01-scan

# 4. Extract to a DIFFERENT volume.
datarescue recover D:\cases\usb-01.img --to D:\cases\usb-01-recovered

# 5. Repair individual damaged files and verify the result.
datarescue reconstruct D:\cases\broken.pdf --to D:\cases\fixed
datarescue verify D:\cases\fixed\broken-rebuilt.pdf

# 6. Report.
datarescue report D:\cases\usb-01.img --format html --out D:\cases\report.html
```

## CLI

```
devices [--image <path>]        analyze [path]        scan <source>
image <source> --to <file>      recover <source>      reconstruct <file>
db <file> [--export <dir>]      dra <file>            verify <file>
integrity manifest|verify|duplicates|schedule
backup create|list|verify|prune      restore --label <L> --to <dir>
forensics timeline|evidence          report <path> [--format html|json|pdf]
status                          version               serve [--port 8787]
```

Exit codes: `0` success, `1` usage, `2` failure, `3` verification failed,
`4` refused for safety reasons.

## Testing

Two runners execute the same assertions:

```sh
cargo test --release -p datarescue_core           # native (libtest + integration)
cargo build --target wasm32-wasip1 -p dr_wasmcheck
node scripts/run-wasm-tests.mjs <path>/dr_wasmcheck.wasm
```

The WASI runner exists because some hardened Windows installs refuse to execute
freshly built unsigned binaries. It covers 21 of the 26 checks; the five that
walk directories are skipped there because Node's WASI has no `fd_readdir`, and
the run reports them as **skipped**, never as passed.

A reproducible dataset (valid, truncated, corrupted, headerless, wrong-extension
files plus a SQLite database and a synthetic "unallocated" image) is generated by:

```sh
python scripts/make_test_dataset.py test-data
```

## Layout

```
core/            engine library (12 engines + DRA), unit + integration tests
apps/cli/        `datarescue` binary, local HTTP API
apps/desktop/    React + TypeScript UI (built bundle in dist/)
apps/wasmcheck/  cross-target self-check runner
scripts/         dataset generator, WASI runner, UI preview server
documentation/   architecture, user guide, security, limitations, status
```

## License

MIT. See `LICENSE`.
