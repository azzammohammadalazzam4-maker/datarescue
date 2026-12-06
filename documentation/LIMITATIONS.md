# Limitations

Everything below is a real limit of this build. The product reports these
conditions as findings and never presents a guess as a recovery.

## Filesystems

- **NTFS**: deleted records are found through the `$MFT`. Records whose fixup
  array is damaged are skipped rather than guessed. Compressed (LZNT1) and
  encrypted (EFS) attributes are not decoded; they are listed as unsupported.
- **FAT12/16/32, exFAT**: deleted directory entries are recovered when their
  cluster chain is still readable. On FAT32 a deleted chain is often cleared, so
  the recovered file is limited to the contiguous run starting at the first
  cluster.
- **ext2/3/4**: single, double and triple indirect blocks are supported together
  with extent trees. Extended attributes are parsed but not exported.
- **Not supported at all**: APFS, HFS+, ReFS, Btrfs, XFS, ZFS, BitLocker, LUKS,
  any RAID reconstruction, and dynamic Windows volumes. They are detected and
  reported as unsupported.
- Boot-sector analysis is heuristic for damaged volumes; it reports the fields
  it could and could not validate.

## Recovery

- Compressed or encrypted content cannot be decoded from raw structures.
- Deflate streams inside salvaged ZIP entries are not decompressed, so a
  recovered `.docx`/`.xlsx` shows its stored parts and CRC status rather than
  rendered documents.
- MP4 files without a `moov` box are trimmed or reported as unindexed; the box
  index is not invented.
- Carving is signature-driven. A format with no signature (plain text) is only
  extracted when text carving is explicitly enabled, and its output is marked
  unverified.
- A "recovered" file is only `verified` when a reference SHA-256 matches. Absent
  a reference, the strongest available claim is `recovered_unverified`.
- Very large images are streamed in windows; a fault in one window is reported
  for that window and does not abort the whole scan.

## Databases

- SQLite: pages with an intact b-tree header are decoded with freelist/orphan
  detection. Deleted rows on the freelist are not recovered, and WAL frames are
  not replayed. Other engines (SQL Server MDF, Oracle, Postgres, MySQL InnoDB)
  are not implemented; they are identified and refused with a reason.

## Reports

- HTML and JSON generations are complete and Arabic-aware (RTL, `lang="ar"`).
- PDF output uses a built-in Helvetica (WinAnsi) writer. Arabic text in a PDF is
  transliterated into a Latin placeholder line that states the limitation; the
  Arabic content is always available in the HTML report. No PDF library is
  bundled, so no font embedding exists.

## Platform and packaging

- The desktop UI is a React application served by the engine over loopback
  (`datarescue serve`), not a Tauri/WebView2 bundle. The UI itself is complete;
  what is missing is native window packaging and code signing.
- Raw device access (`\\.\PhysicalDriveN`) requires Administrator. Without
  elevation, drives are listed and images are analysed but sector-level reads
  fail with an explicit permission error.
- SMART health is best-effort: it is read via `smartctl` when present, otherwise
  reported as `unknown` with `source: unavailable`. It is never invented.
- Windows Application Control policies may block freshly built unsigned
  executables on this machine; the test suite therefore also runs as a WebAssembly
  module (`wasm32-wasip1`). Five directory-walking checks are skipped there
  because Node's WASI implementation has no `fd_readdir`.

## DRA

- DRA is a heuristic decision procedure with documented weights. It is evaluated
  on the controlled fixtures in the test suite; it is not a statistically
  validated model and its confidence is an ordinal score, not a probability.
- Only formats with a reconstruction strategy produce repair hypotheses.

## Things this tool will not do

- Write to, or "repair in place", the analysed source.
- Fabricate file names, timestamps, owners or sizes it did not read.
- Claim success from an extension, a magic number alone, or an unchecked copy.
- Decrypt anything, bypass permissions, or recover data the user cannot prove
  they own.
