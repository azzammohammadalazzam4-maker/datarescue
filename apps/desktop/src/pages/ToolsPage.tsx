import { useState } from 'react'
import {
  api,
  formatBytes,
  type Corruption,
  type DbReport,
  type Inspection,
  type ReconstructResult,
  type TimelineEvent,
} from '../api'
import { useI18n } from '../i18n'
import {
  Alert,
  Badge,
  Button,
  Card,
  Empty,
  Field,
  Findings,
  Stat,
  verificationLabel,
  verificationTone,
} from '../ui'

type Tab = 'repair' | 'db' | 'integrity' | 'forensics'

export function ToolsPage({ destination: initialDestination }: { destination: string }) {
  const { t } = useI18n()
  const [tab, setTab] = useState<Tab>('repair')

  const tabs: { key: Tab; label: string }[] = [
    { key: 'repair', label: t('tools.repair') },
    { key: 'db', label: t('tools.db') },
    { key: 'integrity', label: t('tools.integrity') },
    { key: 'forensics', label: t('tools.forensics') },
  ]

  return (
    <>
      <div className="page-head">
        <div>
          <h1 className="page-title">{t('tools.title')}</h1>
          <p className="page-sub">{t('tools.subtitle')}</p>
        </div>
      </div>

      <div className="tabs" role="tablist">
        {tabs.map((item) => (
          <button
            key={item.key}
            className="tab"
            role="tab"
            aria-selected={tab === item.key}
            onClick={() => setTab(item.key)}
          >
            {item.label}
          </button>
        ))}
      </div>

      {tab === 'repair' ? <RepairTool destination={initialDestination} /> : null}
      {tab === 'db' ? <DatabaseTool /> : null}
      {tab === 'integrity' ? <IntegrityTool /> : null}
      {tab === 'forensics' ? <TimelineTool /> : null}
    </>
  )
}

function RepairTool({ destination: initial }: { destination: string }) {
  const { t } = useI18n()
  const [file, setFile] = useState('')
  const [destination, setDestination] = useState(initial)
  const [inspection, setInspection] = useState<Inspection | null>(null)
  const [corruption, setCorruption] = useState<Corruption | null>(null)
  const [result, setResult] = useState<ReconstructResult | null>(null)
  const [error, setError] = useState('')
  const [busy, setBusy] = useState<'analyze' | 'repair' | ''>('')

  const analyze = () => {
    setBusy('analyze')
    setError('')
    api
      .analyze(file)
      .then((data) => {
        setInspection(data.inspection ?? null)
        setCorruption(data.corruption ?? null)
        if (!data.inspection) setError(t('tools.notPossible'))
      })
      .catch((reason: Error) => setError(reason.message))
      .finally(() => setBusy(''))
  }

  const repair = () => {
    setBusy('repair')
    setError('')
    api
      .reconstruct(file, destination)
      .then(setResult)
      .catch((reason: Error) => setError(reason.message))
      .finally(() => setBusy(''))
  }

  return (
    <div className="stack">
      <Card>
        <p className="stat-label" style={{ marginTop: 0 }}>
          {t('tools.repairHint')}
        </p>
        <div className="row">
          <Field label={t('common.path')} value={file} onChange={setFile} placeholder="D:\\broken.pdf" />
          <Field label={t('common.destination')} value={destination} onChange={setDestination} />
        </div>
        <div className="row" style={{ marginTop: 12 }}>
          <Button onClick={analyze} disabled={!file} busy={busy === 'analyze'}>
            {t('common.analyze')}
          </Button>
          <Button variant="primary" onClick={repair} disabled={!file || !destination} busy={busy === 'repair'}>
            {t('tools.repair')}
          </Button>
        </div>
      </Card>

      {error ? <Alert>{error}</Alert> : null}

      {inspection ? (
        <div className="grid cols-3">
          <Stat label={t('common.format')} value={inspection.detectedFormat} />
          <Stat label={t('common.size')} value={formatBytes(inspection.size)} />
          <Stat
            label={t('common.status')}
            value={
              <Badge tone={inspection.valid ? 'ok' : inspection.partial ? 'warn' : 'danger'}>
                {inspection.valid ? 'valid' : inspection.partial ? 'partial' : 'failed'}
              </Badge>
            }
          />
        </div>
      ) : null}

      {result ? (
        <Card title={result.success ? t('tools.repaired') : t('tools.notPossible')}>
          {result.success ? (
            <>
              <dl className="kv">
                <dt>{t('common.path')}</dt>
                <dd className="mono">{result.written}</dd>
                <dt>{t('common.size')}</dt>
                <dd>{result.bytes ? formatBytes(result.bytes) : '—'}</dd>
                <dt>{t('common.status')}</dt>
                <dd>
                  <Badge tone={verificationTone(result.verification)}>
                    {verificationLabel(result.verification)}
                  </Badge>
                </dd>
              </dl>
              <ul className="muted" style={{ marginBottom: 0 }}>
                {(result.operations ?? []).map((operation) => (
                  <li key={operation}>{operation}</li>
                ))}
              </ul>
            </>
          ) : (
            <Empty>{result.findings?.[0]?.evidence ?? t('tools.notPossible')}</Empty>
          )}
          {result.findings ? <Findings findings={result.findings} /> : null}
        </Card>
      ) : null}

      {corruption ? (
        <Card title={t('common.findings')}>
          <Findings findings={corruption.findings} />
        </Card>
      ) : null}
    </div>
  )
}

function DatabaseTool() {
  const { t } = useI18n()
  const [file, setFile] = useState('')
  const [report, setReport] = useState<DbReport | null>(null)
  const [error, setError] = useState('')
  const [busy, setBusy] = useState(false)

  const run = () => {
    setBusy(true)
    setError('')
    api
      .database(file)
      .then(setReport)
      .catch((reason: Error) => setError(reason.message))
      .finally(() => setBusy(false))
  }

  return (
    <div className="stack">
      <Card>
        <p className="stat-label" style={{ marginTop: 0 }}>
          {t('tools.dbHint')}
        </p>
        <div className="row">
          <Field label={t('common.path')} value={file} onChange={setFile} placeholder="D:\\app.sqlite" />
          <Button variant="primary" onClick={run} disabled={!file} busy={busy}>
            {t('common.analyze')}
          </Button>
        </div>
      </Card>

      {error ? <Alert>{error}</Alert> : null}

      {report ? (
        <>
          <div className="grid cols-3">
            <Stat label="pages" value={report.pagesTotal} />
            <Stat label={t('tools.tables')} value={report.tables.length} />
            <Stat label={t('common.status')} value={report.pagesUnreachable ? `${report.pagesUnreachable} orphan` : 'ok'} />
          </div>
          <Card title={t('tools.tables')}>
            {report.tables.length === 0 ? (
              <Empty>{t('common.empty')}</Empty>
            ) : (
              <div className="table-wrap">
                <table>
                  <thead>
                    <tr>
                      <th>{t('common.name')}</th>
                      <th>{t('common.files')}</th>
                      <th>{t('common.status')}</th>
                    </tr>
                  </thead>
                  <tbody>
                    {report.tables.map((table) => (
                      <tr key={table.name}>
                        <td className="mono">{table.name}</td>
                        <td>{table.rowCount}</td>
                        <td>{table.orphan ? <Badge tone="warn">orphan</Badge> : <Badge tone="ok">ok</Badge>}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
          </Card>
          <Card title={t('common.findings')}>
            <Findings findings={report.findings} />
          </Card>
        </>
      ) : null}
    </div>
  )
}

function IntegrityTool() {
  const { t } = useI18n()
  const [directory, setDirectory] = useState('')
  const [manifest, setManifest] = useState<{ entries: { path: string; size: number; sha256: string }[] } | null>(null)
  const [duplicates, setDuplicates] = useState<{ sha256: string; paths: string[]; wastedBytes: number }[]>([])
  const [error, setError] = useState('')
  const [busy, setBusy] = useState(false)

  const run = () => {
    setBusy(true)
    setError('')
    api
      .integrity(directory)
      .then((data) => {
        setManifest(data.manifest)
        setDuplicates(data.duplicates)
      })
      .catch((reason: Error) => setError(reason.message))
      .finally(() => setBusy(false))
  }

  return (
    <div className="stack">
      <Card>
        <p className="stat-label" style={{ marginTop: 0 }}>
          {t('tools.integrityHint')}
        </p>
        <div className="row">
          <Field label={t('common.path')} value={directory} onChange={setDirectory} placeholder="D:\\photos" />
          <Button variant="primary" onClick={run} disabled={!directory} busy={busy}>
            {t('common.analyze')}
          </Button>
        </div>
      </Card>

      {error ? <Alert>{error}</Alert> : null}

      {manifest ? (
        <>
          <div className="grid cols-3">
            <Stat label={t('common.files')} value={manifest.entries.length} />
            <Stat
              label={t('common.size')}
              value={formatBytes(manifest.entries.reduce((sum, entry) => sum + entry.size, 0))}
            />
            <Stat label={t('tools.duplicates')} value={duplicates.length} />
          </div>
          <Card title={t('common.details')}>
            <div className="table-wrap">
              <table>
                <thead>
                  <tr>
                    <th>{t('common.path')}</th>
                    <th>{t('common.size')}</th>
                    <th>SHA-256</th>
                  </tr>
                </thead>
                <tbody>
                  {manifest.entries.slice(0, 100).map((entry) => (
                    <tr key={entry.path}>
                      <td className="mono">{entry.path}</td>
                      <td>{formatBytes(entry.size)}</td>
                      <td className="mono">{entry.sha256.slice(0, 16)}…</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          </Card>
          {duplicates.length > 0 ? (
            <Card title={t('tools.duplicates')}>
              {duplicates.map((group) => (
                <div key={group.sha256} className="finding">
                  <strong>{group.paths.length} ×</strong> <Badge tone="warn">{formatBytes(group.wastedBytes)}</Badge>
                  <div className="mono">{group.paths.join(' · ')}</div>
                </div>
              ))}
            </Card>
          ) : null}
        </>
      ) : null}
    </div>
  )
}

function TimelineTool() {
  const { t } = useI18n()
  const [directory, setDirectory] = useState('')
  const [events, setEvents] = useState<TimelineEvent[]>([])
  const [error, setError] = useState('')
  const [busy, setBusy] = useState(false)

  const run = () => {
    setBusy(true)
    setError('')
    api
      .timeline(directory)
      .then(setEvents)
      .catch((reason: Error) => setError(reason.message))
      .finally(() => setBusy(false))
  }

  return (
    <div className="stack">
      <Card>
        <p className="stat-label" style={{ marginTop: 0 }}>
          {t('tools.forensicsHint')}
        </p>
        <div className="row">
          <Field label={t('common.path')} value={directory} onChange={setDirectory} placeholder="D:\\evidence" />
          <Button variant="primary" onClick={run} disabled={!directory} busy={busy}>
            {t('common.analyze')}
          </Button>
        </div>
      </Card>

      {error ? <Alert>{error}</Alert> : null}

      {events.length > 0 ? <Stat label={t('tools.events')} value={events.length} /> : null}

      <Card title={t('tools.forensics')}>
        {events.length === 0 ? (
          <Empty>{t('common.empty')}</Empty>
        ) : (
          <div className="table-wrap">
            <table>
              <thead>
                <tr>
                  <th>UTC</th>
                  <th>{t('common.status')}</th>
                  <th>{t('common.path')}</th>
                </tr>
              </thead>
              <tbody>
                {events.slice(0, 200).map((event, index) => (
                  <tr key={`${event.path}-${index}`}>
                    <td className="mono">{event.utc}</td>
                    <td>
                      <Badge>{event.kind}</Badge>
                    </td>
                    <td className="mono">{event.path}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </Card>
    </div>
  )
}
