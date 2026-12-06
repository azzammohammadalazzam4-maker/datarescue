import { useEffect, useState } from 'react'
import { api, formatBytes, type Device } from '../api'
import { useI18n } from '../i18n'
import { Icon } from '../icons'
import { Badge, Button, Card } from '../ui'

export function HomePage({ onStart, engine }: { onStart: () => void; engine: 'checking' | 'online' | 'offline' }) {
  const { t, lang } = useI18n()
  const [devices, setDevices] = useState<Device[]>([])
  const [destination, setDestination] = useState('')

  useEffect(() => {
    if (engine !== 'online') return
    api.devices().then(setDevices).catch(() => undefined)
    api.settings().then((s) => setDestination(s.defaultDestination)).catch(() => undefined)
  }, [engine])

  return (
    <>
      <section className="hero">
        <div className="row" style={{ alignItems: 'center', gap: 10 }}>
          <Badge tone={engine === 'online' ? 'ok' : engine === 'offline' ? 'danger' : 'default'}>
            {engine === 'online' ? t('home.ready') : engine === 'offline' ? t('home.offline') : '…'}
          </Badge>
          <Badge>{t('common.source')} · read-only</Badge>
        </div>
        <h1>{t('home.hello')}</h1>
        <p>{t('home.subtitle')}</p>
        <div className="hero-actions">
          <Button variant="primary" large onClick={onStart}>
            <Icon name="restore" />
            {t('home.start')}
          </Button>
        </div>
      </section>

      <div className="grid cols-3" style={{ marginTop: 16 }}>
        <Card>
          <div className="stat">
            <span className="stat-value">{devices.length || '—'}</span>
            <span className="stat-label">{t('home.devices')}</span>
          </div>
          <div style={{ marginTop: 10, display: 'grid', gap: 6 }}>
            {devices.slice(0, 3).map((device) => (
              <div key={device.id} className="row" style={{ justifyContent: 'space-between', alignItems: 'center' }}>
                <span className="mono">{device.mount}</span>
                <span className="stat-label">{device.filesystem || device.kind}</span>
              </div>
            ))}
            {devices.length === 0 ? <span className="stat-label">{t('devices.none')}</span> : null}
          </div>
        </Card>

        <Card title={t('home.destination')}>
          <div className="mono" style={{ overflowWrap: 'anywhere' }}>
            {destination || '—'}
          </div>
          <p className="stat-label" style={{ marginBottom: 0 }}>
            {devices[0] ? `${formatBytes(devices[0].freeBytes)} ${t('devices.free')}` : ''}
          </p>
        </Card>

        <Card title={t('nav.backup')}>
          <p style={{ margin: 0, color: 'var(--muted)', fontSize: 13.5 }}>
            {lang === 'ar'
              ? 'احتفظ بنسخة موثّقة من ملفاتك المهمة قبل أي عملية.'
              : 'Keep a verified copy of important files before any operation.'}
          </p>
        </Card>
      </div>

      <Card title={lang === 'ar' ? 'لماذا هذا آمن' : 'Why this is safe'}>
        <p className="stat-label" style={{ margin: 0 }}>
          {t('home.safety')}
        </p>
      </Card>
    </>
  )
}
