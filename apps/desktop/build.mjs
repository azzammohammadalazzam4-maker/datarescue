// Production build for the desktop UI.
//
// Uses esbuild directly. Vite is still configured (vite.config.ts) for teams
// whose environment allows Rollup's native module; some hardened Windows
// configurations block unsigned native addons, and this script keeps the UI
// buildable there. Output: dist/index.html + dist/assets/{app.js,app.css}.

import { build } from 'esbuild'
import { copyFile, mkdir, readFile, writeFile } from 'node:fs/promises'

const result = await build({
  entryPoints: ['src/main.tsx'],
  outdir: 'dist/assets',
  bundle: true,
  minify: true,
  sourcemap: false,
  target: ['es2022'],
  jsx: 'automatic',
  loader: { '.woff2': 'file', '.svg': 'file' },
  entryNames: 'app',
  assetNames: 'asset-[hash]',
  legalComments: 'none',
  define: { 'process.env.NODE_ENV': '"production"' },
  metafile: true,
})

await mkdir('dist', { recursive: true })
const template = await readFile('index.html', 'utf8')
const html = template
  .replace(
    '<script type="module" src="/src/main.tsx"></script>',
    '<link rel="stylesheet" href="./assets/app.css" />\n    <script type="module" src="./assets/app.js"></script>',
  )
  .replace('dir="rtl"', 'dir="rtl"')
await writeFile('dist/index.html', html)
await copyFile('index.html', 'dist/index.source.html')

const outputs = Object.keys(result.metafile?.outputs ?? {})
let bytes = 0
for (const file of outputs) {
  try {
    const contents = await readFile(file)
    bytes += contents.byteLength
  } catch {
    // ignore
  }
}
console.log(`built ${outputs.length} asset(s), ${(bytes / 1024).toFixed(1)} KiB`)
