# Contributing

## Ground rules

1. **Never write to a source.** Any code path that writes must go through
   `security::ensure_separate_destination` and `security::safe_join`.
2. **No fabricated results.** If a structure cannot be read, report a finding
   with the offset and the reason. Never invent names, sizes, timestamps or
   success.
3. **No panic on file-controlled input.** Use the bounds-checked readers in
   `util.rs`; return an error with an offset.
4. **Zero runtime dependencies.** New crates need an explicit discussion; the
   dependency-free build is a product requirement (offline, auditable, portable).

## Before opening a pull request

```sh
cargo check --offline --all-targets
cargo test --release                 # or the WASI runner if binaries are blocked
python scripts/make_test_dataset.py test-data
(cd apps/desktop && npx tsc --noEmit)
```

Add a fixture and an assertion for every new format or repair path, in both
`apps/wasmcheck/src/main.rs` and `core/tests/engines.rs` where it applies.

## Code style

- `cargo fmt` and `cargo clippy -- -D warnings` should be clean.
- Findings carry `code`, `severity`, `message` and `evidence`; the evidence must
  cite a byte offset or a measured value.
- Public functions return `Result<_, String>` with actionable messages.
- Comments explain *why* (a structural constraint, a format quirk), not *what*.

## Commit messages

`area: imperative summary` — e.g. `reconstruct: rebuild ZIP central directory from local headers`.
