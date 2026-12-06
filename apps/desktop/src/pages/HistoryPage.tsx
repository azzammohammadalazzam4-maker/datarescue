import { useEffect, useState } from 'react'
import { api } from '../api'
import { useI18n } from '../i18n'
import { Alert, Badge, Button, Card, Empty, Field } from '../ui'

type Row = Record<string, unknown>

export function HistoryPage() {
  const { t } = useI18n()
  const [tab, setTab] = useState<'ops' | 'report'>('ops')
  const [rows, setRows] = useState<Row[]>([])
  const [target, setTarget] = useState('')
  const [html, setHtml] = useState('')
  const [error, setError] = useState('')
  const [busy, setBusy] = useState(false)

  useEffect(() => {
    if (tab !== 'ops') return
    let alive = true
    Promise.all([
      api.history('scans').catch(() => [] as unknown[]),
      api.history('recoveries').catch(() => [] as unknown[]),
      api.history('backups').catch(() => [] as unknown[]),
    ])
      .then(([scans, recoveries, backups]) => {
        if (!alive) return
        setRows([...scans, ...recoveries, ...backups] as Row[])
      })
      .catch((reason: Error) => alive && setError(reason.message))
    return () => {
      alive = false
    }
  }, [tab])

  const generate = () => {
    setBusy(true)
    setError('')
    api
      .reportPreview(target)
      .then((result) => setHtml(result.html))
      .catch((reason: Error) => setError(reason.message))
      .finally(() => setBusy(false))
  }

  return (
    <>
      <div className="page-head">
        <div>
          <h1 className="page-title">{t('history.title')}</h1>
        </div>
      </div>

      <div className="tabs" role="tablist">
        <button className="tab" role="tab" aria-selected={tab === 'ops'} onClick={() => setTab('ops')}>
          {t('history.ops')}
        </button>
        <button className="tab" role="tab" aria-selected={tab === 'report'} onClick={() => setTab('report')}>
          {t('history.report')}
        </button>
      </div>

      {error ? <Alert>{error}</Alert> : null}

      {tab === 'ops' ? (
        <Card>
          <p className="stat-label" style={{ marginTop: 0 }}>
            {t('history.opsHint')}
          </p>
          {rows.length === 0 ? (
            <Empty>{t('common.empty')}</Empty>
          ) : (
            <div className="table-wrap">
              <table>
                <thead>
                  <tr>
                    <th>#</th>
                    <th>{t('common.details')}</th>
                    <th>{t('common.status')}</th>
                  </tr>
                </thead>
                <tbody>
                  {rows.slice(0, 100).map((row, index) => (
                    <tr key={index}>
                      <td>{index + 1}</td>
                      <td className="mono" style={{ maxWidth: 640, overflow: 'hidden', textOverflow: 'ellipsis' }}>
                        {JSON.stringify(row)}
                      </td>
                      <td>
                        <Badge>recorded</Badge>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
        </Card>
      ) : (
        <Card>
          <p className="stat-label" style={{ marginTop: 0 }}>
            {t('history.reportHint')}
          </p>
          <div className="row">
            <Field label={t('common.path')} value={target} onChange={setTarget} placeholder="D:\\file.pdf" />
            <Button variant="primary" onClick={generate} disabled={!target} busy={busy}>
              {t('history.generate')}
            </Button>
          </div>
          {html ? (
            <iframe className="report-frame" title="DATARESCUE report" srcDoc={html} sandbox="" style={{ marginTop: 14 }} />
          ) : null}
        </Card>
      )}
    </>
  )
}
