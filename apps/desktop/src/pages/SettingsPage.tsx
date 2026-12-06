import { useState } from 'react'
import type { Settings } from '../api'
import { useI18n } from '../i18n'
import { Badge, Button, Card, Field } from '../ui'

export function SettingsPage({
  settings,
  onChange,
}: {
  settings: Settings
  onChange: (patch: Partial<Settings>) => void
}) {
  const { t } = useI18n()
  const [destination, setDestination] = useState(settings.defaultDestination)
  const [saved, setSaved] = useState(false)

  const save = () => {
    onChange({ defaultDestination: destination })
    setSaved(true)
    window.setTimeout(() => setSaved(false), 2000)
  }

  return (
    <>
      <div className="page-head">
        <div>
          <h1 className="page-title">{t('settings.title')}</h1>
          <p className="page-sub">{t('settings.subtitle')}</p>
        </div>
        {saved ? <Badge tone="ok">{t('settings.saved')}</Badge> : null}
      </div>

      <div className="stack">
        <Card title={t('settings.appearance')}>
          <div className="row" style={{ gap: 24, alignItems: 'flex-start' }}>
            <div className="field" style={{ flex: '0 0 auto' }}>
              <label>{t('common.language')}</label>
              <div className="row" style={{ gap: 8 }}>
                <Button
                  variant={settings.language === 'ar' ? 'primary' : 'default'}
                  onClick={() => onChange({ language: 'ar' })}
                >
                  العربية
                </Button>
                <Button
                  variant={settings.language === 'en' ? 'primary' : 'default'}
                  onClick={() => onChange({ language: 'en' })}
                >
                  English
                </Button>
              </div>
            </div>
            <div className="field" style={{ flex: '0 0 auto' }}>
              <label>{t('common.theme')}</label>
              <div className="row" style={{ gap: 8 }}>
                <Button
                  variant={settings.theme === 'light' ? 'primary' : 'default'}
                  onClick={() => onChange({ theme: 'light' })}
                >
                  ☀ Light
                </Button>
                <Button
                  variant={settings.theme === 'dark' ? 'primary' : 'default'}
                  onClick={() => onChange({ theme: 'dark' })}
                >
                  ☾ Dark
                </Button>
              </div>
            </div>
          </div>
        </Card>

        <Card title={t('settings.destination')}>
          <div className="row" style={{ alignItems: 'flex-end' }}>
            <Field
              label={t('settings.destination')}
              value={destination}
              onChange={setDestination}
              placeholder="E:\\recovered"
            />
            <Button variant="primary" onClick={save}>
              {t('settings.save')}
            </Button>
          </div>
        </Card>

        <Card title={t('settings.options')}>
          <label style={{ display: 'flex', gap: 10, alignItems: 'center' }}>
            <input
              type="checkbox"
              checked={settings.includeTextCarving}
              onChange={(event) => onChange({ includeTextCarving: event.target.checked })}
            />
            {t('settings.textCarving')}
          </label>
          <p className="stat-label" style={{ marginBottom: 0, marginTop: 10 }}>
            {t('settings.safety')}
          </p>
        </Card>
      </div>
    </>
  )
}
