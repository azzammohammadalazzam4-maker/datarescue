import { useEffect, useMemo, useState } from 'react'
import {
  api,
  formatBytes,
  type Candidate,
  type Device,
  type RecoveryResult,
  type ScanResult,
} from '../api'
import { useI18n } from '../i18n'
import {
  Alert,
  Badge,
  Button,
  Card,
  Empty,
  Field,
  SelectField,
  Stat,
  Steps,
  verificationLabel,
  verificationTone,
} from '../ui'

type Step = 0 | 1 | 2

export function RecoverPage({ destination: initialDestination }: { destination: string }) {
  const { t } = useI18n()
  const [step, setStep] = useState<Step>(0)
  const [devices, setDevices] = useState<Device[]>([])
  // Two independent inputs, one effective source: a path typed by hand wins
  // over the dropdown, so the two controls never fight over a shared value.
  const [device, setDevice] = useState('')
  const [path, setPath] = useState('')
  const source = path.trim() || device
  const [destination, setDestination] = useState(initialDestination)
  const [scan, setScan] = useState<ScanResult | null>(null)
  const [recovery, setRecovery] = useState<RecoveryResult | null>(null)
  const [error, setError] = useState('')
  const [busy, setBusy] = useState<'scan' | 'recover' | ''>('')

  useEffect(() => {
    api.devices().then(setDevices).catch(() => undefined)
    api
      .settings()
      .then((settings) => setDestination((current) => current || settings.defaultDestination))
      .catch(() => undefined)
  }, [])

  useEffect(() => {
    if (!destination && initialDestination) setDestination(initialDestination)
  }, [initialDestination, destination])

  const candidates: Candidate[] = scan?.candidates ?? []

  const summary = useMemo(() => {
    const byFormat = new Map<string, { count: number; bytes: number }>()
    let bytes = 0
    let valid = 0
    for (const candidate of candidates) {
      bytes += candidate.length
      if (candidate.valid) valid += 1
      const entry = byFormat.get(candidate.format) ?? { count: 0, bytes: 0 }
      entry.count += 1
      entry.bytes += candidate.length
      byFormat.set(candidate.format, entry)
    }
    return { byFormat: [...byFormat.entries()].sort((a, b) => b[1].count - a[1].count), bytes, valid }
  }, [candidates])

  const runScan = () => {
    setError('')
    setBusy('scan')
    setRecovery(null)
    api
      .scan(source, 500)
      .then((result) => {
        setScan(result)
        setStep(1)
      })
      .catch((reason: Error) => setError(reason.message))
      .finally(() => setBusy(''))
  }

  const runRecover = () => {
    setError('')
    setBusy('recover')
    api
      .recover(source, destination, Math.min(candidates.length || 200, 200))
      .then((result) => {
        setRecovery(result)
        setStep(2)
      })
      .catch((reason: Error) => setError(reason.message))
      .finally(() => setBusy(''))
  }

  const restart = () => {
    setStep(0)
    setScan(null)
    setRecovery(null)
    setDevice('')
    setPath('')
    setError('')
  }

  return (
    <>
      <div className="page-head">
        <div>
          <h1 className="page-title">{t('recover.title')}</h1>
          <p className="page-sub">{t('recover.subtitle')}</p>
        </div>
      </div>

      <Steps
        active={step}
        labels={[t('recover.step.choose'), t('recover.step.scan'), t('recover.step.save')]}
      />

      {error ? <Alert>{error}</Alert> : null}

      {step === 0 ? (
        <Card>
          <div className="stack">
            <div className="row">
              <SelectField
                label={t('recover.fromDevice')}
                value={device}
                onChange={(value) => {
                  setDevice(value)
                  setPath('')
                }}
                placeholder={t('recover.chooseDevice')}
                options={devices.map((device) => ({
                  value: device.mount,
                  label: `${device.mount} · ${device.filesystem || device.kind} · ${formatBytes(device.totalBytes)}`,
                }))}
              />
              <Field
                label={t('recover.orPath')}
                value={path}
                onChange={(value) => {
                  setPath(value)
                  if (value) setDevice('')
                }}
                placeholder={t('recover.pathPlaceholder')}
              />
            </div>
            <div className="row">
              <Button variant="primary" onClick={runScan} disabled={!source} busy={busy === 'scan'}>
                {t('recover.scanNow')}
              </Button>
            </div>
            <p className="stat-label" style={{ margin: 0 }}>
              {t('home.safety')}
            </p>
          </div>
        </Card>
      ) : null}

      {step === 1 ? (
        <div className="stack">
          <div className="grid cols-3">
            <Stat label={t('recover.found')} value={candidates.length} note={t('common.files')} />
            <Stat label={t('common.size')} value={formatBytes(summary.bytes)} />
            <Stat label={t('common.format')} value={summary.byFormat.length} />
          </div>

          {candidates.length === 0 ? (
            <Card>
              <Empty>{t('recover.nothing')}</Empty>
              <div className="row" style={{ justifyContent: 'center', marginTop: 14 }}>
                <Button onClick={restart}>{t('recover.scanAgain')}</Button>
              </div>
            </Card>
          ) : (
            <>
              <Card title={t('common.details')}>
                <div className="table-wrap">
                  <table>
                    <thead>
                      <tr>
                        <th>{t('common.format')}</th>
                        <th>{t('common.files')}</th>
                        <th>{t('common.size')}</th>
                      </tr>
                    </thead>
                    <tbody>
                      {summary.byFormat.map(([format, entry]) => (
                        <tr key={format}>
                          <td>{format}</td>
                          <td>{entry.count}</td>
                          <td>{formatBytes(entry.bytes)}</td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                </div>
              </Card>

              <Card title={t('recover.where')}>
                <div className="row" style={{ alignItems: 'flex-end' }}>
                  <Field
                    label={t('common.destination')}
                    value={destination}
                    onChange={setDestination}
                    hint={t('recover.whereHint')}
                  />
                  <Button
                    variant="primary"
                    onClick={runRecover}
                    disabled={!destination}
                    busy={busy === 'recover'}
                  >
                    {t('recover.go')}
                  </Button>
                  <Button variant="ghost" onClick={restart}>
                    {t('common.back')}
                  </Button>
                </div>
              </Card>
            </>
          )}
        </div>
      ) : null}

      {step === 2 && recovery ? (
        <div className="stack">
          <div className="grid cols-3">
            <Stat label={t('recover.verified')} value={recovery.verified} />
            <Stat label={t('recover.partial')} value={recovery.partial} />
            <Stat label={t('recover.failed')} value={recovery.failed} />
          </div>

          <Card
            title={t('recover.done')}
            actions={
              <Button variant="ghost" onClick={restart}>
                {t('recover.scanAgain')}
              </Button>
            }
          >
            <div className="table-wrap">
              <table>
                <thead>
                  <tr>
                    <th>{t('common.name')}</th>
                    <th>{t('common.size')}</th>
                    <th>{t('common.status')}</th>
                  </tr>
                </thead>
                <tbody>
                  {recovery.results.map((result, index) => (
                    <tr key={`${result.name ?? index}`}>
                      <td className="mono">{result.name ?? '—'}</td>
                      <td>{result.bytes ? formatBytes(result.bytes) : '—'}</td>
                      <td>
                        <Badge tone={verificationTone(result.verification)}>
                          {verificationLabel(result.verification)}
                        </Badge>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
            <p className="stat-label" style={{ marginBottom: 0 }}>
              {t('common.destination')}: <span className="mono">{recovery.destination}</span>
            </p>
          </Card>
        </div>
      ) : null}
    </>
  )
}
