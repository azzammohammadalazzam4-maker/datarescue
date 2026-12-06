// Development preview server for the desktop UI.
//
// Serves apps/desktop/dist and proxies /api/* to a running `datarescue serve`
// instance (default 127.0.0.1:8787). This is a development convenience only:
// in production the engine serves the same files itself.

import { createServer } from 'node:http'
import { readFile } from 'node:fs/promises'
import { request as httpRequest } from 'node:http'
import { extname, join, normalize } from 'node:path'

// PORT may be predefined by the host with an empty/zero value; use PREVIEW_PORT.
const port = Number(process.env.PREVIEW_PORT || 5175)
const apiPort = Number(process.env.API_PORT ?? 8787)
const root = process.argv[2] ?? 'apps/desktop/dist'

const types = {
  '.html': 'text/html; charset=utf-8',
  '.js': 'text/javascript; charset=utf-8',
  '.css': 'text/css; charset=utf-8',
  '.svg': 'image/svg+xml',
  '.json': 'application/json',
  '.woff2': 'font/woff2',
  '.png': 'image/png',
}

const server = createServer(async (req, res) => {
  if (req.url?.startsWith('/api/')) {
    const proxied = httpRequest(
      { hostname: '127.0.0.1', port: apiPort, path: req.url, method: req.method, headers: req.headers },
      (upstream) => {
        res.writeHead(upstream.statusCode ?? 502, upstream.headers)
        upstream.pipe(res)
      },
    )
    proxied.on('error', () => {
      res.writeHead(502, { 'Content-Type': 'application/json' })
      res.end(JSON.stringify({ error: 'engine is not running (datarescue serve)' }))
    })
    req.pipe(proxied)
    return
  }

  const path = normalize(decodeURIComponent((req.url ?? '/').split('?')[0]))
  const file = join(root, path === '/' || path === '\\' ? 'index.html' : path)
  try {
    const body = await readFile(file)
    res.writeHead(200, {
      'Content-Type': types[extname(file)] ?? 'application/octet-stream',
      'Cache-Control': 'no-store',
      'X-Content-Type-Options': 'nosniff',
    })
    res.end(body)
  } catch {
    try {
      const body = await readFile(join(root, 'index.html'))
      res.writeHead(200, { 'Content-Type': 'text/html; charset=utf-8' })
      res.end(body)
    } catch {
      res.writeHead(404)
      res.end('not found')
    }
  }
})

server.listen(port, '127.0.0.1', () => {
  console.log(`UI preview: http://127.0.0.1:${port}  (api proxy -> 127.0.0.1:${apiPort})`)
})
