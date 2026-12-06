// DEMO API — for developing and reviewing the UI without the engine running.
//
// This is NOT the DATARESCUE engine: every number below is fixture data, so a
// screen filled from here proves the interface works, not that recovery works.
// The real server is `datarescue serve` (apps/cli/src/server.rs), which serves
// the same routes from real engine output.
//
//   node scripts/demo-api.mjs [port]      # default 8787

import { createServer } from 'node:http'

const port = Number(process.argv[2] || process.env.DEMO_API_PORT || 8787)

const devices = [
  {
    id: 'd1',
    name: 'USB DRIVE',
    mount: 'D:',
    kind: 'removable',
    filesystem: 'FAT32',
    label: 'USB DRIVE',
    serial: 1234567,
    totalBytes: 16_000_000_000,
    freeBytes: 6_100_000_000,
    removable: true,
    readOnly: false,
    health: { status: 'healthy', source: 'smartctl', detail: 'no reallocated sectors' },
  },
  {
    id: 'd2',
    name: 'System',
    mount: 'C:',
    kind: 'fixed',
    filesystem: 'NTFS',
    label: '',
    serial: 987654,
    totalBytes: 512_000_000_000,
    freeBytes: 143_000_000_000,
    removable: false,
    readOnly: false,
    health: { status: 'unknown', source: 'unavailable', detail: 'smartctl not installed' },
  },
]

const formats = ['pdf', 'jpg', 'png', 'zip', 'mp4', 'mp3']
const candidates = Array.from({ length: 47 }, (_, index) => {
  const format = formats[index % formats.length]
  return {
    id: `c${index}`,
    name: `recovered-${String(index + 1).padStart(3, '0')}.${format}`,
    format,
    offset: 8192 + index * 40_960,
    length: 12_000 + ((index * 7919) % 900_000),
    source: 'carve',
    method: 'signature',
    confidence: index % 7 === 0 ? 0.55 : 0.9,
    valid: index % 7 !== 0,
    notes: [],
    metadata: {},
  }
})

const scanResult = {
  source: 'D:',
  filesystem: null,
  candidateCount: candidates.length,
  candidates,
}

const settings = {
  language: 'ar',
  theme: 'light',
  defaultDestination: 'E:\\recovered',
  maxScanBytes: 0,
  includeTextCarving: false,
  retentionDays: 30,
}

const snapshots = [
  {
    version: 'v0003',
    createdUtc: '2026-12-06T09:41:00Z',
    source: 'D:\\projects',
    notes: [],
    entries: Array.from({ length: 128 }, (_, index) => ({
      path: `src/file-${index}.ts`,
      size: 1200 + index,
      sha256: 'a'.repeat(64),
      storedIn: null,
    })),
  },
  {
    version: 'v0002',
    createdUtc: '2026-12-05T18:20:00Z',
    source: 'D:\\projects',
    notes: [],
    entries: Array.from({ length: 121 }, (_, index) => ({
      path: `src/file-${index}.ts`,
      size: 1100 + index,
      sha256: 'b'.repeat(64),
      storedIn: null,
    })),
  },
]

function readBody(req) {
  return new Promise((resolve) => {
    let data = ''
    req.on('data', (chunk) => (data += chunk))
    req.on('end', () => {
      try {
        resolve(data ? JSON.parse(data) : {})
      } catch {
        resolve({})
      }
    })
  })
}

const routes = {
  'GET /api/status': () => ({
    product: 'DATARESCUE',
    slogan: 'Recover. Reconstruct. Verify. Protect.',
    version: '0.1.0',
    dataRoot: 'C:\\Users\\you\\AppData\\Roaming\\DATARESCUE',
    deviceCount: devices.length,
    settings,
    recentScans: [],
    recentRecoveries: [],
  }),
  'GET /api/devices': () => devices,
  'GET /api/settings': () => settings,
  'POST /api/settings': (body) => Object.assign(settings, body),
  'POST /api/scan': () => scanResult,
  'POST /api/recover': (body) => ({
    destination: body.destination ?? 'E:\\recovered',
    verified: 41,
    partial: 4,
    failed: 2,
    results: candidates.slice(0, 12).map((candidate, index) => ({
      name: candidate.name,
      format: candidate.format,
      written: `${body.destination ?? 'E:\\recovered'}\\${candidate.name}`,
      bytes: candidate.length,
      verification: index % 9 === 0 ? 'failed' : index % 6 === 0 ? 'recovered_unverified' : 'verified',
      error: index % 9 === 0 ? 'structure invalid after extraction' : undefined,
    })),
  }),
  'POST /api/analyze': (body) => ({
    inspection: {
      path: body.source,
      size: 379_112,
      sha256: 'c'.repeat(64),
      detectedFormat: 'pdf',
      declaredExtension: 'pdf',
      extensionMismatch: false,
      valid: false,
      partial: true,
      summary: 'xref table missing, %%EOF present',
      modifiedUtc: '2026-12-01T10:00:00Z',
      details: { version: '1.4', objects: '12', xref: 'missing' },
      findings: [],
    },
    corruption: {
      path: body.source,
      format: 'pdf',
      size: 379_112,
      valid: false,
      partial: true,
      reconstructable: true,
      statistics: { zeroRegions: '1' },
      findings: [
        {
          severity: 'warning',
          code: 'PDF_NO_XREF',
          message: 'Cross-reference table is missing',
          evidence: 'no "xref" keyword before trailer',
        },
      ],
    },
    plan: null,
  }),
  'POST /api/reconstruct': (body) => ({
    success: true,
    written: `${body.destination}\\broken-rebuilt.pdf`,
    bytes: 379,
    operations: ['rebuilt xref table', 'rewrote trailer', 'appended %%EOF'],
    partial: false,
    verification: 'verified',
    findings: [],
  }),
  'POST /api/db': () => ({
    header: { pageSize: 4096, pageCount: 42, freelistPages: 2, textEncoding: 1, schemaCookie: 3 },
    pagesTotal: 42,
    pagesUnreachable: 2,
    tables: [
      { name: 'files', rootPage: 2, orphan: false, columns: ['id', 'name'], rowCount: 40, sql: '', sample: [] },
      { name: 'sessions', rootPage: 4, orphan: false, columns: ['id', 'started_at'], rowCount: 1, sql: '', sample: [] },
    ],
    findings: [],
  }),
  'POST /api/integrity': () => ({
    manifest: {
      root: 'D:\\photos',
      entries: Array.from({ length: 6 }, (_, index) => ({
        path: `photos/img-${index + 1}.jpg`,
        size: 2_400_000 + index * 1000,
        sha256: 'd'.repeat(64),
      })),
    },
    duplicates: [
      { sha256: 'e'.repeat(64), paths: ['photos/img-1.jpg', 'photos/copy of img-1.jpg'], wastedBytes: 2_400_000 },
    ],
  }),
  'POST /api/forensics/timeline': () => [
    { timestamp: 1765000000, utc: '2026-12-06T08:00:00Z', kind: 'created', path: 'evidence/disk.img', detail: '' },
    { timestamp: 1765003600, utc: '2026-12-06T09:00:00Z', kind: 'modified', path: 'evidence/notes.txt', detail: '' },
    { timestamp: 1765007200, utc: '2026-12-06T10:00:00Z', kind: 'accessed', path: 'evidence/report.html', detail: '' },
  ],
  'POST /api/backup': () => snapshots[0],
  'POST /api/restore': (body) => ({
    restored: 128,
    problems: [],
    destination: body.to ?? 'E:\\restore',
  }),
  'POST /api/report/preview': (body) => ({
    title: body.target ?? 'report',
    html: `<!doctype html><html lang="ar" dir="rtl"><body style="font-family:sans-serif;padding:24px">
      <h1 style="margin:0 0 8px">تقرير DATARESCUE</h1>
      <p style="color:#555;margin:0 0 16px">${body.target ?? ''}</p>
      <p>هذه معاينة توضيحية من الـ API التجريبي، وليست تقرير المحرك الحقيقي.</p>
      </body></html>`,
  }),
}

const server = createServer(async (req, res) => {
  const url = new URL(req.url ?? '/', `http://127.0.0.1:${port}`)
  const key = `${req.method} ${url.pathname}`
  const send = (status, body) => {
    res.writeHead(status, { 'Content-Type': 'application/json; charset=utf-8', 'Cache-Control': 'no-store' })
    res.end(JSON.stringify(body))
  }

  if (key === 'GET /api/backups') return send(200, snapshots)
  if (key === 'GET /api/history') return send(200, [])

  const handler = routes[key]
  if (!handler) return send(404, { error: `demo api: no route for ${key}` })
  const body = req.method === 'POST' ? await readBody(req) : {}
  send(200, handler(body))
})

server.listen(port, '127.0.0.1', () => {
  console.log(`demo api (fixtures, not the engine): http://127.0.0.1:${port}`)
})
