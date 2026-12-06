// Runs a Rust test binary compiled for wasm32-wasip1 under Node's WASI.
//
// Why this exists: on the machine where DATARESCUE was developed, Windows
// Smart App Control refused to execute freshly built unsigned Windows binaries
// ("An Application Control policy has blocked this file"). We do not weaken a
// security control to run tests, so the same test crate is also compiled to
// WebAssembly and executed in a sandboxed WASI runtime. The assertions, the
// library and the test data are identical.

import { WASI } from 'node:wasi';
import { readFile } from 'node:fs/promises';
import { mkdtempSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

const [wasmPath, ...extra] = process.argv.slice(2);
if (!wasmPath) {
  console.error('usage: node scripts/run-wasm-tests.mjs <test.wasm> [args...]');
  process.exit(2);
}

const hostTemp = mkdtempSync(join(tmpdir(), 'dr-wasi-'));
const preopens = { '/tmp': hostTemp };

const wasi = new WASI({
  version: 'preview1',
  args: ['engines', ...extra],
  env: { RUST_TEST_THREADS: '1', RUST_BACKTRACE: '1', DR_WORK: '/tmp' },
  preopens,
  returnOnExit: true,
});

const bytes = await readFile(wasmPath);
const module = await WebAssembly.compile(bytes);
const instance = await WebAssembly.instantiate(module, wasi.getImportObject());
const code = wasi.start(instance);
process.exit(code ?? 0);
