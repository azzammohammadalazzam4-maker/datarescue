// Shared presentation pieces. Small on purpose: every page composes these.

import type { ReactNode } from 'react'
import type { Finding } from './api'

export function Card({
  title,
  children,
  actions,
}: {
  title?: string
  children: ReactNode
  actions?: ReactNode
}) {
  return (
    <section className="card">
      {title || actions ? (
        <div className="row" style={{ justifyContent: 'space-between', alignItems: 'center', marginBottom: 12 }}>
          {title ? <h3 style={{ margin: 0 }}>{title}</h3> : <span />}
          {actions}
        </div>
      ) : null}
      {children}
    </section>
  )
}

export function Stat({ label, value, note }: { label: string; value: ReactNode; note?: string }) {
  return (
    <div className="card stat">
      <span className="stat-value">{value}</span>
      <span className="stat-label">{label}</span>
      {note ? <span className="stat-label">{note}</span> : null}
    </div>
  )
}

export function Field({
  label,
  value,
  onChange,
  placeholder,
  type = 'text',
  hint,
}: {
  label: string
  value: string
  onChange: (value: string) => void
  placeholder?: string
  type?: string
  hint?: string
}) {
  const id = `f-${label.replace(/\s+/g, '-')}`
  return (
    <div className="field">
      <label htmlFor={id}>{label}</label>
      <input
        id={id}
        className="input"
        type={type}
        value={value}
        placeholder={placeholder}
        onChange={(event) => onChange(event.target.value)}
        spellCheck={false}
        autoComplete="off"
      />
      {hint ? <span className="stat-label">{hint}</span> : null}
    </div>
  )
}

export function SelectField({
  label,
  value,
  onChange,
  options,
  placeholder,
}: {
  label: string
  value: string
  onChange: (value: string) => void
  options: { value: string; label: string }[]
  placeholder?: string
}) {
  const id = `s-${label.replace(/\s+/g, '-')}`
  return (
    <div className="field">
      <label htmlFor={id}>{label}</label>
      <select id={id} className="input" value={value} onChange={(event) => onChange(event.target.value)}>
        {placeholder ? <option value="">{placeholder}</option> : null}
        {options.map((option) => (
          <option key={option.value} value={option.value}>
            {option.label}
          </option>
        ))}
      </select>
    </div>
  )
}

export function Button({
  children,
  onClick,
  disabled,
  variant = 'default',
  busy,
  large,
  type = 'button',
}: {
  children: ReactNode
  onClick?: () => void
  disabled?: boolean
  variant?: 'default' | 'primary' | 'ghost'
  busy?: boolean
  large?: boolean
  type?: 'button' | 'submit'
}) {
  return (
    <button
      type={type}
      className={`btn ${variant === 'default' ? '' : variant} ${large ? 'lg' : ''}`}
      onClick={onClick}
      disabled={disabled || busy}
    >
      {busy ? <span className="spinner" aria-hidden="true" /> : null}
      {children}
    </button>
  )
}

export function Badge({ tone = 'default', children }: { tone?: 'default' | 'ok' | 'warn' | 'danger'; children: ReactNode }) {
  return <span className={`badge ${tone === 'default' ? '' : tone}`}>{children}</span>
}

export function Empty({ children }: { children: ReactNode }) {
  return <div className="empty">{children}</div>
}

export function Alert({ children, tone = 'danger' }: { children: ReactNode; tone?: 'danger' | 'info' }) {
  return (
    <div className={`alert ${tone === 'info' ? 'info' : ''}`} role={tone === 'danger' ? 'alert' : undefined}>
      {children}
    </div>
  )
}

export function Findings({ findings }: { findings: Finding[] }) {
  if (findings.length === 0) return null
  return (
    <div style={{ marginTop: 12 }}>
      {findings.map((finding, index) => (
        <div key={`${finding.code}-${index}`} className={`finding ${finding.severity}`}>
          <strong>{finding.message}</strong>{' '}
          <Badge>{finding.code}</Badge>
          <div className="mono muted">{finding.evidence}</div>
        </div>
      ))}
    </div>
  )
}

export function Steps({ labels, active }: { labels: string[]; active: number }) {
  return (
    <div className="steps">
      {labels.map((label, index) => (
        <div key={label} className="step" data-active={index === active} data-done={index < active}>
          <span className="step-index" aria-hidden="true">
            {index < active ? '✓' : index + 1}
          </span>
          {label}
        </div>
      ))}
    </div>
  )
}

export function verificationTone(value?: string): 'ok' | 'warn' | 'danger' | 'default' {
  if (!value) return 'default'
  if (value === 'verified') return 'ok'
  if (value === 'partially_recovered' || value === 'recovered_unverified') return 'warn'
  if (value === 'failed') return 'danger'
  return 'default'
}

export function verificationLabel(value?: string): string {
  if (!value) return '—'
  if (value === 'verified') return '✓ verified'
  if (value === 'partially_recovered') return '◐ partial'
  if (value === 'recovered_unverified') return '? unverified'
  if (value === 'failed') return '✕ failed'
  return value
}
