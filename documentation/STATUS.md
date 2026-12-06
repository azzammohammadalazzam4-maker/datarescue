# Development status

Build date of this report: 2026-12-06. Everything is stated as verified here or
listed as unverified — nothing is claimed from intention.

## Build

| Item | Command | Result |
| --- | --- | --- |
| Workspace type-check | `cargo check --offline` | **ok** (0 errors; 4 warnings: unused `u16_be`, `percent_in_use`, `inode_count`, `authors`) |
| Engine + CLI build | `cargo build --target wasm32-wasip1 -p dr_wasmcheck` | **ok** |
| Cross-target self-check | `node scripts/run-wasm-tests.mjs dr_wasmcheck.wasm` | **21 passed, 0 failed, 5 skipped** (exit 0) |
| Desktop UI type-check | `npx tsc --noEmit` (React + TS) | **ok**, 0 errors |
| Desktop UI bundle | `npm run build` | **ok** — `dist/index.html`, `app.js` ~275 KB, `app.css` bundled |
| UI render check | bundle served on 127.0.0.1, DOM inspected and clicked through | **ok** — 7 screens, RTL, guided recovery flow, light and dark |

## Engine verification detail

The cross-target runner exercises real bytes, not mocks:

- signature detection for PDF/PNG/JPEG/ZIP/MP4/MP3/SQLite, and rejection of
  256 KiB of random data (0 candidates);
- carving of three signatures planted between random blocks: 3 candidates, all
  byte-exact after extraction;
- structural validation of valid, truncated and header-broken files;
- PDF reconstruction: a broken file's xref is rebuilt, output 379 bytes, and the
  rebuilt file re-validates;
- PNG CRC repair, ZIP central-directory rebuild, MP4/MP3 trimming;
- SQLite header parse + container repair;
- DRA hypothesis selection and rejection on a contradictory reference hash;
- SHA-256 against the FIPS test vectors, CRC-32 against the standard vector;
- JSON parser round-trip, malformed input errors, and escape handling;
- SAFE-JOIN and separate-destination guards, including traversal attempts
  with both separators (`../../etc/passwd`, `..\..\boot.ini`, `/abs/path.txt`).

Skipped on WASI (5): `integrity_drift`, `duplicates`, `backup_cycle`,
`backup_prune`, `timeline`. Node's WASI has no `fd_readdir`, so directory walking
cannot run there. These paths exist and are covered by the native test files,
but **the native `cargo test` run could not be executed on this machine** (see
blocked items), so they are reported as skipped, not as passing.

## Desktop UI

Seven screens against the local API, built around one flow (choose a source →
scan → save): Home, Recover, Devices, Tools, Backup, History & reports,
Settings. Arabic RTL and English LTR, light and dark themes, preferences kept in
`localStorage` so the UI still opens when the engine is down.

Verified in a browser at 1280×860: the shell mounts, all seven screens render,
the theme switch applies, and the recovery flow was driven end to end (select
device `D:` → scan → 47 candidates grouped by format → recover → per-file
verification badges: 41 verified / 4 partial / 2 failed). No console errors; no
request left the loopback origin.

**Caveat:** that run used `scripts/demo-api.mjs`, a fixture server that
implements the same routes, because the engine binary cannot be executed on this
machine. So the UI-to-API contract, request shapes and rendering are verified;
the engine's own responses are not. The offline banner path was also seen for
real (it appeared before the fixture server was started).

## Defect found and fixed during verification

`security::safe_join` split the candidate name on the host separator only, so on
a Unix-hosted run `..\..\boot.ini` was treated as a single file name and passed
the traversal check — a real escape on Windows. It now validates the name
against **both** `/` and `\`, rejects `.`/`..`/empty components, drive and
alternate-stream prefixes (`:`), NUL bytes, absolute prefixes and names over
4096 bytes. The check that caught it (`safety_guards`) failed before the fix and
passes after it; the run is only reported as green with the fix in place.

The self-check also aborted before printing its summary because `check_safety`
called `std::env::temp_dir()`, which panics on `wasm32-wasip1`; the fixture now
derives a sibling directory from its sandbox and the summary is always printed.

## Blocked on this machine

Windows Application Control (Smart App Control = On) refuses to execute freshly
built unsigned binaries:

```
An Application Control policy has blocked this file. (os error 4551)
```

This affects `cargo test`, `cargo run` and the engine binary itself. It also
blocks Rollup's native module (`ERR_DLOPEN_FAILED`), which is why the UI is built
with esbuild (`apps/desktop/build.mjs`); `vite build` remains available on
machines without that policy. The policy was **not** disabled — that is the
user's security setting.

Consequences: the CLI's help text, exit codes and HTTP routes were reviewed in
source and type-checked, but end-to-end CLI execution (a real `scan` against a
real image, a real `serve` session) has not been performed on this machine. That
is the top item to verify on an unrestricted host.

## Remaining work, honestly listed

1. Native `cargo test --release` run (needs an unrestricted host), which unblocks
   the 5 skipped directory checks.
2. End-to-end CLI smoke test on real media and a real `serve` session against the
   UI.
3. Optional: Tauri window packaging and code signing.
4. Optional: deflate support for salvaged ZIP entries; MP4 `moov` synthesis.
5. Clean the four compiler warnings.
