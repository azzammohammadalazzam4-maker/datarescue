# Security model

## Guarantees

1. **Read-only analysis.** Sources are opened with read access only. The recovery
   and reconstruction paths write exclusively to a destination validated by
   `security::ensure_separate_destination`, which canonicalises both paths and
   refuses a destination that is the source or lies inside it.
2. **Path containment.** Every output name is produced by `security::safe_join`,
   which rejects `..`, absolute paths, drive prefixes, NUL bytes, reserved
   Windows device names (`CON`, `NUL`, `COM1`…) and over-long components. Names
   derived from recovered metadata cannot escape the destination directory.
3. **No execution of recovered data.** Nothing extracted is executed, opened by
   a shell, or passed to an interpreter. Reports escape all interpolated values.
4. **Loopback only.** `datarescue serve` binds `127.0.0.1` and rejects requests
   whose `Host` is not loopback, which blocks DNS-rebinding. It has no
   authentication by design: it is a local single-user API. Do not expose it.
5. **Bounded inputs.** JSON bodies, carved candidate counts, scan limits and
   report sizes are capped. Parsers return errors with offsets instead of
   panicking; no `unwrap` is used on file-controlled data in the engine.
6. **No telemetry, no cloud.** The binary makes no network requests. The only
   optional external process is `smartctl`, invoked for a health read.
7. **Evidence integrity.** Forensics bundles hash every file before and after
   copying and record the operator, case id, timestamps and tool version, then
   hash the manifest itself (`chain.json`). Mismatches are reported, not hidden.
8. **Audited writes.** Settings, history and backups are written through the
   data root; each recovery, reconstruction, backup and restore appends an entry
   to `audit/audit.jsonl` with the source, destination, counts and timestamp.

## Threat model

| Threat | Mitigation |
| --- | --- |
| Malicious image file attempts path traversal via a filename | `safe_join`, sanitised names, containment check |
| Crafted structure causes a panic or huge allocation | bounds-checked readers, explicit size caps, error returns |
| Accidental overwrite of the evidence | separate-destination guard, no in-place repair path |
| Report HTML injection | HTML escaping of every interpolated value and attribute |
| Local web page attacks the API via the browser | loopback bind + `Host` allow-list; no CORS headers granted |
| Tampering with a backup | per-object SHA-256 stored in the snapshot, verified on restore |

## Accepted risks

- The HTTP API has no token. Any local process running as the same user can call
  it. Running it only while needed is the mitigation.
- Raw device access needs Administrator; with that privilege the tool can read
  any sector of any attached disk. The read-only contract is enforced in code,
  not by the OS.
- Recovered files are untrusted input. Open them in a container or a VM if the
  source media is untrusted.

## Reporting a vulnerability

Open a private advisory (see `../SECURITY.md` for the policy and contact path)
with: the format or structure involved, a minimal sample if it can be shared
safely, and the observed behaviour. Please do not attach live personal data.
