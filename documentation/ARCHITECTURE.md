# Architecture

## Shape

DATARESCUE is a Rust workspace with no third-party crates. That is a deliberate
engineering decision, not a shortcut:

- the tool must run on an unprivileged machine with no network and no install
  step, including on a USB stick;
- every primitive that matters for correctness (SHA-256, CRC-32, JSON, CLI
  parsing, NTFS runlists, SQLite varints) is small enough to own and test;
- a zero-dependency tree makes builds reproducible and audit-friendly, which
  matters for a tool that handles evidence.

```
core/src/
  json.rs         JSON value, serializer, parser (state machine, no panics)
  hash.rs         SHA-256 (streaming), CRC-32, hex
  util.rs         byte order readers, UTC formatting, name sanitising, entropy
  security.rs     source/destination guards, safe_join, audit log, limits
  model.rs        shared domain types (findings, devices, candidates...)
  store.rs        settings + append-only JSONL history
  signatures.rs   content-based format registry
  validate.rs     per-format structural validators
  storage.rs      ENGINE 01 discovery, imaging, SMART probe
  filesystem.rs   ENGINE 02 boot sectors + diagnostics
  fat.rs          FAT12/16/32 + exFAT directory walking
  ntfs.rs         NTFS $MFT records, fixups, attributes, runlists
  ext4.rs         ext2/3/4 superblock, inodes, extent trees
  carve.rs        ENGINE 03 signature carving + extraction
  corruption.rs   ENGINE 04 damage analysis
  reconstruct.rs  ENGINE 05 per-format repair
  sqlite.rs       ENGINE 06 pages, b-trees, records, exports
  integrity.rs    ENGINE 07 manifests, drift, duplicates, schedule plan
  backup.rs       ENGINE 08 incremental versioned backups
  intelligence.rs ENGINE 09 evidence-based method selection
  verify.rs       ENGINE 10 classification
  forensics.rs    ENGINE 11 timeline, evidence bundles
  report.rs       ENGINE 12 JSON/HTML/PDF
  dra.rs          Data Reconstruction Analysis
apps/cli/src/
  main.rs         argument parsing, dispatch, exit codes, help
  commands.rs     command implementations (shared by CLI and HTTP API)
  ops.rs          integrity / backup / forensics commands
  server.rs       loopback HTTP API + static UI serving
```

## Data flow for a recovery

1. `storage::Source::open` records the size and rejects a missing path. Raw
   devices are opened read-only and documented as requiring elevation.
2. `filesystem::analyze` parses the boot sector and emits findings with the byte
   offsets that justify them.
3. The filesystem-specific module (`ntfs`, `fat`, `ext4`) enumerates deleted
   entries: unallocated MFT records with surviving data runs, deleted FAT
   directory entries, or unallocated ext inodes whose extents survived.
4. `carve::carve` streams the source in 8 MiB windows with a 64-byte overlap,
   records signature hits with absolute offsets, then measures each candidate by
   reading its internal structure. A candidate whose structure cannot be at
   least partially interpreted is dropped, and MP3 needs three consecutive valid
   frames, so random data yields nothing.
5. `recover` extracts candidates through `security::safe_join` into a
   destination that `ensure_separate_destination` proved is not the source.
6. Every extracted file goes through `verify::verify_file`, which re-identifies
   the format from content, re-validates the structure and only then assigns a
   class.
7. The operation is appended to the audit log (`audit/audit.jsonl`) and the
   history stream.

## DRA decision procedure

`dra::analyze` builds competing hypotheses, not a single guess:

| hypothesis | when generated |
| --- | --- |
| `identity` | always |
| `truncate-to-valid-boundary` | the validator reports a usable extent |
| `rebuild-container` | a reconstruction strategy exists for the format |
| `usable-prefix` | a structurally interpretable prefix exists |

Each hypothesis is scored on weighted, measured dimensions: structural validity
(0.45), recovered extent (0.20), internal metadata consistency (0.15), internal
checksum agreement (0.20, PNG CRC / ZIP stored-entry CRC), and agreement with a
user-supplied SHA-256 (0.30). A hypothesis that violates mandatory structures or
contradicts the known-good hash is rejected outright, regardless of score. The
decision records every observation and keeps a list of remaining uncertainties.

This is a documented research heuristic. It is not claimed to be scientifically
proven; it is evaluated by the test suite on controlled damaged files.

## Deviations from the brief (with reasons)

| Brief | Implemented as | Why |
| --- | --- | --- |
| Tauri 2 desktop shell | React + TypeScript UI served by the engine on `127.0.0.1` | Tauri needs the MSVC toolchain and a WebView2 build; on this machine no MSVC linker is installed and Windows Application Control blocks unsigned native modules. The UI is still a local-first desktop application with no cloud dependency, and `serve` binds loopback only. |
| SQLite for app state | append-only JSONL history + JSON settings | keeps the binary self-contained with zero crates; the data model and auditability are unchanged |
| `Serde` request/response | hand-written JSON | zero dependencies; parser is fuzz-resistant (no panics, position-reporting errors) |
| PDF reports | PDF writer with Helvetica (WinAnsi) | Arabic is fully rendered in HTML/JSON; the PDF states its own limitation rather than emitting broken glyphs |
| `tokio` for concurrency | OS threads per HTTP connection | avoids a runtime dependency for a local single-user API |

## Adding an engine or format

1. Add the magic and detection in `signatures.rs`.
2. Add a validator in `validate.rs` returning `usable_length` and findings.
3. If repair is meaningful, add a strategy in `reconstruct.rs` and register it
   in `lib.rs::reconstruct_available`.
4. Add a hypothesis check in `dra.rs` if extra evidence (checksums) exists.
5. Extend `apps/wasmcheck` and `core/tests/engines.rs` with a damaged fixture.
6. Update `README.md` status table and `documentation/LIMITATIONS.md`.
