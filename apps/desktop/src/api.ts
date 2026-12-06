// Typed client for the local DATARESCUE engine API.
// Every value here comes from real engine output; nothing is simulated.

export type Health = { status: string; source: string; detail: string }
export type Device = {
  id: string
  name: string
  mount: string
  kind: string
  filesystem: string
  label: string
  serial: number
  totalBytes: number
  freeBytes: number
  removable: boolean
  readOnly: boolean
  health: Health
}
export type Finding = { severity: 'info' | 'warning' | 'critical'; code: string; message: string; evidence: string }
export type Inspection = {
  path: string
  size: number
  sha256: string
  detectedFormat: string
  declaredExtension: string
  extensionMismatch: boolean
  valid: boolean
  partial: boolean
  summary: string
  modifiedUtc: string
  details: Record<string, string>
  findings: Finding[]
}
export type Corruption = {
  path: string
  format: string
  size: number
  valid: boolean
  partial: boolean
  reconstructable: boolean
  statistics: Record<string, string>
  findings: Finding[]
}
export type Recommendation = {
  method: string
  applicable: boolean
  rationale: string
  risk: string
  order: number
  evidence: string[]
}
export type Plan = {
  format: string
  damageClass: string
  feasibility: string
  recommendations: Recommendation[]
  notes: string[]
}
export type Candidate = {
  id: string
  name: string
  format: string
  offset: number
  length: number
  source: string
  method: string
  confidence: number
  valid: boolean
  notes: string[]
  metadata: Record<string, string>
}
export type ScanResult = {
  source: string
  filesystem: unknown
  candidateCount: number
  candidates: Candidate[]
  truncated?: boolean
}
export type Verification = {
  class: string
  sha256: string
  size: number
  checks: { name: string; passed: boolean; detail: string }[]
  findings: Finding[]
}
export type RecoveryResult = {
  destination: string
  verified: number
  partial: number
  failed: number
  results: {
    name?: string
    format?: string
    written?: string
    bytes?: number
    verification?: string
    error?: string
  }[]
}
export type ReconstructResult = {
  success: boolean
  written?: string
  bytes?: number
  operations?: string[]
  partial?: boolean
  verification?: string
  findings?: Finding[]
}
export type DbTable = {
  name: string
  rootPage: number
  orphan: boolean
  columns: string[]
  rowCount: number
  sql: string
  sample: unknown[][]
}
export type DbReport = {
  header: { pageSize: number; pageCount: number; freelistPages: number; textEncoding: number; schemaCookie: number } | null
  pagesTotal: number
  pagesUnreachable: number
  tables: DbTable[]
  findings: Finding[]
}
export type DraEvidence = { dimension: string; observed: string; weight: number; passed: boolean }
export type DraHypothesis = {
  strategy: string
  description: string
  score: number
  accepted: boolean
  rejection: string | null
  evidence: DraEvidence[]
  outputBytes: number
  findings: Finding[]
}
export type DraDecision = {
  format: string
  hypotheses: DraHypothesis[]
  chosen: string | null
  confidence: number
  explanation: string
  uncertainty: string[]
}
export type Status = {
  product: string
  slogan: string
  version: string
  dataRoot: string
  deviceCount: number
  settings: Settings
  recentScans: unknown[]
  recentRecoveries: unknown[]
}
export type Settings = {
  language: 'ar' | 'en'
  theme: 'dark' | 'light'
  defaultDestination: string
  maxScanBytes: number
  includeTextCarving: boolean
  retentionDays: number
  dataRoot?: string
}
export type TimelineEvent = { timestamp: number; utc: string; kind: string; path: string; detail: string }
export type Snapshot = {
  version: string
  createdUtc: string
  source: string
  notes: string[]
  entries: { path: string; size: number; sha256: string; storedIn: string | null }[]
}

async function request<T>(path: string, init?: RequestInit): Promise<T> {
  const response = await fetch(path, {
    ...init,
    headers: { 'Content-Type': 'application/json', ...(init?.headers ?? {}) },
    cache: 'no-store',
  })
  const text = await response.text()
  let body: unknown = null
  try {
    body = text ? JSON.parse(text) : null
  } catch {
    throw new Error(`Unexpected response from the engine: ${text.slice(0, 200)}`)
  }
  if (!response.ok) {
    const message = (body as { error?: string } | null)?.error ?? `Request failed (${response.status})`
    throw new Error(message)
  }
  return body as T
}

export const api = {
  status: () => request<Status>('/api/status'),
  devices: () => request<Device[]>('/api/devices'),
  settings: () => request<Settings>('/api/settings'),
  saveSettings: (settings: Partial<Settings>) =>
    request<Settings>('/api/settings', { method: 'POST', body: JSON.stringify(settings) }),
  analyze: (source: string) =>
    request<{ inspection?: Inspection; corruption?: Corruption; plan?: Plan; filesystem?: unknown; error?: string }>(
      '/api/analyze',
      { method: 'POST', body: JSON.stringify({ source }) },
    ),
  scan: (source: string, limit = 500, includeText = false) =>
    request<ScanResult>('/api/scan', {
      method: 'POST',
      body: JSON.stringify({ source, limit, includeText }),
    }),
  recover: (source: string, destination: string, limit = 200) =>
    request<RecoveryResult>('/api/recover', {
      method: 'POST',
      body: JSON.stringify({ source, destination, limit }),
    }),
  verify: (file: string, sha256?: string) =>
    request<Verification>('/api/verify', {
      method: 'POST',
      body: JSON.stringify({ file, sha256 }),
    }),
  reconstruct: (file: string, destination: string) =>
    request<ReconstructResult>('/api/reconstruct', {
      method: 'POST',
      body: JSON.stringify({ file, destination }),
    }),
  database: (file: string) => request<DbReport>('/api/db', { method: 'POST', body: JSON.stringify({ file }) }),
  dra: (file: string, sha256?: string) =>
    request<DraDecision>('/api/dra', { method: 'POST', body: JSON.stringify({ file, sha256 }) }),
  integrity: (directory: string) =>
    request<{ manifest: { root: string; entries: { path: string; size: number; sha256: string }[] }; duplicates: { sha256: string; paths: string[]; wastedBytes: number }[] }>(
      '/api/integrity',
      { method: 'POST', body: JSON.stringify({ directory }) },
    ),
  backup: (source: string, label: string, root: string) =>
    request<Snapshot>('/api/backup', { method: 'POST', body: JSON.stringify({ source, label, root }) }),
  backups: (label: string, root: string) =>
    request<Snapshot[]>(`/api/backups?label=${encodeURIComponent(label)}&root=${encodeURIComponent(root)}`),
  restore: (label: string, root: string, to: string, version?: string) =>
    request<{ restored: number; problems: string[]; destination: string }>('/api/restore', {
      method: 'POST',
      body: JSON.stringify({ label, root, to, version }),
    }),
  timeline: (directory: string) =>
    request<TimelineEvent[]>('/api/forensics/timeline', { method: 'POST', body: JSON.stringify({ directory }) }),
  reportPreview: (target: string) =>
    request<{ html: string; title: string }>('/api/report/preview', {
      method: 'POST',
      body: JSON.stringify({ target }),
    }),
  history: (stream: string) => request<unknown[]>(`/api/history?stream=${encodeURIComponent(stream)}`),
}

export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return '0 B'
  const units = ['B', 'KiB', 'MiB', 'GiB', 'TiB']
  let value = bytes
  let unit = 0
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024
    unit += 1
  }
  return unit === 0 ? `${bytes} B` : `${value.toFixed(2)} ${units[unit]}`
}

export function formatDate(iso: string): string {
  if (!iso) return '—'
  const date = new Date(iso)
  if (Number.isNaN(date.getTime())) return iso
  return date.toLocaleString()
}
