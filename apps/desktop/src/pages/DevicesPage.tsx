import { useCallback, useEffect, useState } from 'react'
import { api, formatBytes, type Device } from '../api'
import { useI18n } from '../i18n'
import { Alert, Badge, Button, Card, Empty } from '../ui'

export function DevicesPage() {
  const { t } = useI18n()
  const [devices, setDevices] = useState<Device[]>([])
  const [error, setError] = useState('')
  const [busy, setBusy] = useState(false)

  const load = useCallback(() => {
    setBusy(true)
    api
      .devices()
      .then((list) => {
        setDevices(list)
        setError('')
      })
      .catch((reason: Error) => setError(reason.message))
      .finally(() => setBusy(false))
  }, [])

  useEffect(load, [load])

  return (
    <>
      <div className="page-head">
        <div>
          <h1 className="page-title">{t('devices.title')}</h1>
          <p className="page-sub">{t('devices.subtitle')}</p>
        </div>
        <Button onClick={load} busy={busy}>
          {t('common.refresh')}
        </Button>
      </div>

      {error ? <Alert>{error}</Alert> : null}

      {devices.length === 0 && !busy ? <Empty>{t('devices.none')}</Empty> : null}

      <div className="grid cols-2" style={{ marginTop: devices.length ? 16 : 0 }}>
        {devices.map((device) => {
          const used = Math.max(device.totalBytes - device.freeBytes, 0)
          const percent = device.totalBytes > 0 ? Math.round((used / device.totalBytes) * 100) : 0
          return (
            <Card key={device.id}>
              <div className="row" style={{ justifyContent: 'space-between', alignItems: 'center' }}>
                <div>
                  <strong style={{ fontSize: 16 }}>{device.mount}</strong>
                  <div className="stat-label">
                    {device.filesystem || device.kind}
                    {device.label ? ` · ${device.label}` : ''}
                  </div>
                </div>
                <Badge
                  tone={
                    device.health.status === 'healthy'
                      ? 'ok'
                      : device.health.status === 'failing'
                        ? 'danger'
                        : 'default'
                  }
                >
                  {device.health.status}
                </Badge>
              </div>

              <div
                style={{
                  height: 8,
                  borderRadius: 999,
                  background: 'var(--surface-2)',
                  margin: '14px 0 8px',
                  overflow: 'hidden',
                }}
                role="presentation"
              >
                <div
                  style={{
                    width: `${percent}%`,
                    height: '100%',
                    background: percent > 90 ? 'var(--danger)' : 'var(--accent)',
                  }}
                />
              </div>
              <div className="row" style={{ justifyContent: 'space-between' }}>
                <span className="stat-label">
                  {formatBytes(used)} / {formatBytes(device.totalBytes)}
                </span>
                <span className="stat-label">
                  {formatBytes(device.freeBytes)} {t('devices.free')}
                </span>
              </div>
            </Card>
          )
        })}
      </div>
    </>
  )
}
