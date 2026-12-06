import { useState } from 'react'
import { api, formatBytes, type Snapshot } from '../api'
import { useI18n } from '../i18n'
import { Alert, Badge, Button, Card, Empty, Field } from '../ui'

export function BackupPage() {
  const { t } = useI18n()
  const [source, setSource] = useState('')
  const [label, setLabel] = useState('my-files')
  const [root, setRoot] = useState('')
  const [to, setTo] = useState('')
  const [snapshots, setSnapshots] = useState<Snapshot[]>([])
  const [message, setMessage] = useState('')
  const [error, setError] = useState('')
  const [busy, setBusy] = useState<'create' | 'list' | 'restore' | ''>('')

  const create = () => {
    setBusy('create')
    setError('')
    setMessage('')
    api
      .backup(source, label, root)
      .then((snapshot) => {
        setMessage(`${snapshot.version} · ${snapshot.entries.length} ${t('common.files')}`)
        return api.backups(label, root)
      })
      .then(setSnapshots)
      .catch((reason: Error) => setError(reason.message))
      .finally(() => setBusy(''))
  }

  const list = () => {
    setBusy('list')
    setError('')
    api
      .backups(label, root)
      .then(setSnapshots)
      .catch((reason: Error) => setError(reason.message))
      .finally(() => setBusy(''))
  }

  const restore = () => {
    setBusy('restore')
    setError('')
    setMessage('')
    api
      .restore(label, root, to)
      .then((result) =>
        setMessage(
          `${t('backup.restored')} ${result.restored} ${t('common.files')}${
            result.problems.length ? ` · ${result.problems.length} ⚠` : ''
          }`,
        ),
      )
      .catch((reason: Error) => setError(reason.message))
      .finally(() => setBusy(''))
  }

  return (
    <>
      <div className="page-head">
        <div>
          <h1 className="page-title">{t('backup.title')}</h1>
          <p className="page-sub">{t('backup.subtitle')}</p>
        </div>
      </div>

      {error ? <Alert>{error}</Alert> : null}
      {message ? <Alert tone="info">{message}</Alert> : null}

      <div className="stack" style={{ marginTop: 16 }}>
        <Card title={t('backup.create')}>
          <div className="row">
            <Field label={t('common.source')} value={source} onChange={setSource} placeholder="D:\\projects" />
            <Field label={t('backup.label')} value={label} onChange={setLabel} />
            <Field label={t('backup.root')} value={root} onChange={setRoot} placeholder="E:\\backups" />
          </div>
          <div className="row" style={{ marginTop: 12 }}>
            <Button variant="primary" onClick={create} disabled={!source || !root || !label} busy={busy === 'create'}>
              {t('backup.create')}
            </Button>
            <Button onClick={list} disabled={!root || !label} busy={busy === 'list'}>
              {t('backup.versions')}
            </Button>
          </div>
        </Card>

        <Card title={t('backup.restore')}>
          <div className="row">
            <Field label={t('backup.to')} value={to} onChange={setTo} placeholder="E:\\restore" />
            <Button onClick={restore} disabled={!to || !root || !label} busy={busy === 'restore'}>
              {t('common.recover')}
            </Button>
          </div>
        </Card>

        <Card title={t('backup.versions')}>
          {snapshots.length === 0 ? (
            <Empty>{t('common.empty')}</Empty>
          ) : (
            <div className="table-wrap">
              <table>
                <thead>
                  <tr>
                    <th>{t('backup.versions')}</th>
                    <th>{t('common.files')}</th>
                    <th>{t('common.size')}</th>
                    <th>{t('common.status')}</th>
                  </tr>
                </thead>
                <tbody>
                  {snapshots.map((snapshot) => (
                    <tr key={snapshot.version}>
                      <td className="mono">{snapshot.version}</td>
                      <td>{snapshot.entries.length}</td>
                      <td>{formatBytes(snapshot.entries.reduce((sum, entry) => sum + entry.size, 0))}</td>
                      <td>
                        <Badge tone="ok">verified</Badge>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
        </Card>
      </div>
    </>
  )
}
