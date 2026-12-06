import { useCallback, useEffect, useMemo, useState } from 'react'
import { api, type Settings } from './api'
import { I18nContext, translate, type Lang } from './i18n'
import { Icon } from './icons'
import { Alert, Badge, Button } from './ui'
import { BackupPage } from './pages/BackupPage'
import { DevicesPage } from './pages/DevicesPage'
import { HistoryPage } from './pages/HistoryPage'
import { HomePage } from './pages/HomePage'
import { RecoverPage } from './pages/RecoverPage'
import { SettingsPage } from './pages/SettingsPage'
import { ToolsPage } from './pages/ToolsPage'

type PageKey = 'home' | 'recover' | 'devices' | 'tools' | 'backup' | 'history' | 'settings'

const NAV: { key: PageKey; icon: string; label: string }[] = [
  { key: 'home', icon: 'home', label: 'nav.home' },
  { key: 'recover', icon: 'restore', label: 'nav.recover' },
  { key: 'devices', icon: 'device', label: 'nav.devices' },
  { key: 'tools', icon: 'tools', label: 'nav.tools' },
  { key: 'backup', icon: 'backup', label: 'nav.backup' },
  { key: 'history', icon: 'history', label: 'nav.history' },
  { key: 'settings', icon: 'settings', label: 'nav.settings' },
]

/** Preferences survive an engine restart (and are still usable while offline). */
function readLocal(): Settings {
  const fallback: Settings = {
    language: 'ar',
    theme: 'light',
    defaultDestination: '',
    maxScanBytes: 0,
    includeTextCarving: false,
    retentionDays: 30,
  }
  try {
    const raw = localStorage.getItem('datarescue.settings')
    return raw ? { ...fallback, ...(JSON.parse(raw) as Partial<Settings>) } : fallback
  } catch {
    return fallback
  }
}

export function App() {
  const [page, setPage] = useState<PageKey>('home')
  const [settings, setSettings] = useState<Settings>(() => readLocal())
  const [engine, setEngine] = useState<'checking' | 'online' | 'offline'>('checking')
  const [visited, setVisited] = useState<PageKey[]>(['home'])

  const connect = useCallback(() => {
    setEngine('checking')
    api
      .status()
      .then((status) => {
        setSettings((current) => {
          const next = { ...current, ...status.settings }
          localStorage.setItem('datarescue.settings', JSON.stringify(next))
          return next
        })
        setEngine('online')
      })
      .catch(() => setEngine('offline'))
  }, [])

  useEffect(connect, [connect])

  const lang: Lang = settings.language
  const theme = settings.theme

  useEffect(() => {
    document.documentElement.dataset.theme = theme
    document.documentElement.lang = lang
    document.documentElement.dir = lang === 'ar' ? 'rtl' : 'ltr'
  }, [theme, lang])

  const i18n = useMemo(
    () => ({
      lang,
      dir: (lang === 'ar' ? 'rtl' : 'ltr') as 'rtl' | 'ltr',
      t: (key: string) => translate(lang, key),
    }),
    [lang],
  )

  const update = (patch: Partial<Settings>) => {
    const next = { ...settings, ...patch }
    setSettings(next)
    localStorage.setItem('datarescue.settings', JSON.stringify(next))
    if (engine === 'online') api.saveSettings(patch).catch(() => undefined)
  }

  const go = (next: PageKey) => {
    setPage(next)
    setVisited((current) => (current.includes(next) ? current : [...current, next]))
  }

  return (
    <I18nContext.Provider value={i18n}>
      <div className="app">
        <aside className="sidebar">
          <div className="brand">
            <div className="brand-mark" aria-hidden="true">
              <Icon name="shield" size={19} />
            </div>
            <div>
              <div className="brand-name">DATARESCUE</div>
              <div className="brand-tag">Recover · Verify</div>
            </div>
          </div>

          <nav aria-label="primary">
            {NAV.map((item) => (
              <button
                key={item.key}
                className="nav-item"
                aria-current={page === item.key ? 'page' : undefined}
                onClick={() => go(item.key)}
              >
                <Icon name={item.icon} />
                {translate(lang, item.label)}
              </button>
            ))}
          </nav>

          <div className="sidebar-footer">
            <div className="row" style={{ gap: 6 }}>
              <Button variant="ghost" onClick={() => update({ language: lang === 'ar' ? 'en' : 'ar' })}>
                {translate(lang, 'app.language')}
              </Button>
              <Button variant="ghost" onClick={() => update({ theme: theme === 'dark' ? 'light' : 'dark' })}>
                {theme === 'dark' ? '☀' : '☾'}
              </Button>
            </div>
            {engine === 'online' ? (
              <Badge tone="ok">● engine</Badge>
            ) : engine === 'offline' ? (
              <Badge tone="danger">● offline</Badge>
            ) : (
              <Badge>…</Badge>
            )}
            <span className="mono">v0.1.0</span>
          </div>
        </aside>

        <main className="main">
          {engine === 'offline' ? (
            <div style={{ marginBottom: 16 }}>
              <Alert>
                <div style={{ display: 'grid', gap: 8 }}>
                  <span>{translate(lang, 'app.offline')}</span>
                  <code className="mono">datarescue serve</code>
                </div>
                <Button variant="ghost" onClick={connect}>
                  {translate(lang, 'app.retry')}
                </Button>
              </Alert>
            </div>
          ) : null}

          {page === 'home' ? <HomePage onStart={() => go('recover')} engine={engine} /> : null}
          {page === 'recover' ? <RecoverPage destination={settings.defaultDestination} /> : null}
          {visited.includes('devices') ? (
            <div hidden={page !== 'devices'}>
              <DevicesPage />
            </div>
          ) : null}
          {visited.includes('tools') ? (
            <div hidden={page !== 'tools'}>
              <ToolsPage destination={settings.defaultDestination} />
            </div>
          ) : null}
          {visited.includes('backup') ? (
            <div hidden={page !== 'backup'}>
              <BackupPage />
            </div>
          ) : null}
          {visited.includes('history') ? (
            <div hidden={page !== 'history'}>
              <HistoryPage />
            </div>
          ) : null}
          {page === 'settings' ? <SettingsPage settings={settings} onChange={update} /> : null}
        </main>
      </div>
    </I18nContext.Provider>
  )
}
