import { useState, type ReactNode } from 'react'
import type { ProbeResult, Proxy, ProxyMode } from './types'

export function Group({
  title,
  subtitle,
  action,
  children,
}: {
  title: string
  subtitle?: string
  action?: ReactNode
  children: ReactNode
}) {
  return (
    <section className="group">
      <div className="group-head">
        <div>
          <h2>{title}</h2>
          {subtitle && <p className="group-sub">{subtitle}</p>}
        </div>
        {action && <div className="group-action">{action}</div>}
      </div>
      {children}
    </section>
  )
}

export function Field({
  label,
  hint,
  extra,
  children,
}: {
  label: string
  hint?: string
  extra?: ReactNode
  children: ReactNode
}) {
  return (
    <div className="field">
      <div className="field-top">
        <span className="field-label">{label}</span>
        {extra}
      </div>
      {children}
      {hint && <small className="field-hint">{hint}</small>}
    </div>
  )
}

export function Switch({
  label,
  hint,
  checked,
  onChange,
}: {
  label: string
  hint?: string
  checked: boolean
  onChange: (checked: boolean) => void
}) {
  return (
    <label className="switch-row">
      <span className="switch-text">
        <span>{label}</span>
        {hint && <small>{hint}</small>}
      </span>
      <input
        type="checkbox"
        role="switch"
        checked={checked}
        onChange={event => onChange(event.target.checked)}
      />
    </label>
  )
}

export function Segmented<T extends string>({
  value,
  options,
  onChange,
  ariaLabel,
}: {
  value: T
  options: { value: T; label: string }[]
  onChange: (value: T) => void
  ariaLabel?: string
}) {
  return (
    <div className="segmented" role="radiogroup" aria-label={ariaLabel}>
      {options.map(option => (
        <button
          key={option.value}
          type="button"
          role="radio"
          aria-checked={value === option.value}
          className={value === option.value ? 'seg-item active' : 'seg-item'}
          onClick={() => onChange(option.value)}
        >
          {option.label}
        </button>
      ))}
    </div>
  )
}

export function SecretInput({
  value,
  placeholder,
  onChange,
}: {
  value: string
  placeholder?: string
  onChange: (value: string) => void
}) {
  const [visible, setVisible] = useState(false)
  return (
    <div className="secret-input">
      <input
        type={visible ? 'text' : 'password'}
        autoComplete="off"
        spellCheck={false}
        value={value}
        placeholder={placeholder}
        onChange={event => onChange(event.target.value)}
      />
      <button
        type="button"
        className="icon-btn"
        aria-label={visible ? '隐藏 API Key' : '显示 API Key'}
        onClick={() => setVisible(v => !v)}
      >
        {visible ? '隐藏' : '显示'}
      </button>
    </div>
  )
}

export function ProxyFields({
  value,
  onChange,
}: {
  value: Proxy
  onChange: (value: Proxy) => void
}) {
  return (
    <>
      <Field label="网络代理">
        <Segmented<ProxyMode>
          ariaLabel="网络代理"
          value={value.mode}
          options={[
            { value: 'direct', label: '直连（推荐）' },
            { value: 'system', label: '系统代理' },
            { value: 'custom', label: '自定义代理' },
          ]}
          onChange={mode => onChange({ ...value, mode })}
        />
      </Field>
      {value.mode === 'custom' && (
        <Field label="代理地址" hint="支持 http://、socks5://、socks5h://">
          <input
            value={value.url}
            placeholder="http://127.0.0.1:7890"
            onChange={event => onChange({ ...value, url: event.target.value })}
          />
        </Field>
      )}
    </>
  )
}

export function ModelPicker({
  label,
  hint,
  value,
  presets,
  onChange,
  onFetch,
  placeholder,
}: {
  label: string
  hint?: string
  value: string
  presets: string[]
  onChange: (model: string) => void
  onFetch: () => Promise<{ models: string[]; note?: string }>
  placeholder?: string
}) {
  const [fetched, setFetched] = useState<string[]>([])
  const [manual, setManual] = useState(false)
  const [loading, setLoading] = useState(false)
  const [status, setStatus] = useState<{ text: string; error: boolean }>()

  const options = Array.from(new Set([...presets, ...fetched, ...(value.trim() ? [value.trim()] : [])]))

  async function refresh() {
    setLoading(true)
    setStatus(undefined)
    try {
      const result = await onFetch()
      setFetched(result.models)
      setManual(false)
      if (!value.trim() && result.models.length > 0) {
        onChange(result.models[0])
      }
      setStatus({
        text: result.note || `已自动获取 ${result.models.length} 个可用模型`,
        error: false,
      })
    } catch (error) {
      setStatus({ text: String(error), error: true })
    } finally {
      setLoading(false)
    }
  }

  return (
    <Field
      label={label}
      hint={hint}
      extra={
        <div className="field-tools">
          <button type="button" className="chip-btn" disabled={loading} onClick={() => void refresh()}>
            {loading ? '获取中…' : '自动获取模型'}
          </button>
          <button
            type="button"
            className="link-btn"
            onClick={() => setManual(m => !m)}
          >
            {manual ? '切回下拉' : '手动输入'}
          </button>
        </div>
      }
    >
      {manual || options.length === 0 ? (
        <input
          value={value}
          placeholder={placeholder ?? '输入模型 ID'}
          onChange={e => onChange(e.target.value)}
        />
      ) : (
        <select value={value} onChange={e => onChange(e.target.value)}>
          {options.map(id => (
            <option key={id} value={id}>
              {id}
            </option>
          ))}
        </select>
      )}
      {status && (
        <output className={status.error ? 'inline-status error' : 'inline-status ok'}>
          {status.text}
        </output>
      )}
    </Field>
  )
}

export function ProbeButton({
  label,
  action,
}: {
  label: string
  action: () => Promise<ProbeResult>
}) {
  const [busy, setBusy] = useState(false)
  const [result, setResult] = useState<{ ok: boolean; summary: string; detail?: string }>()

  async function run() {
    setBusy(true)
    setResult(undefined)
    try {
      const probe = await action()
      setResult({ ok: true, summary: probe.summary, detail: probe.detail })
    } catch (error) {
      setResult({ ok: false, summary: '连接失败', detail: String(error) })
    } finally {
      setBusy(false)
    }
  }

  return (
    <div className="probe-wrap">
      <button type="button" className="secondary-btn" onClick={() => void run()} disabled={busy}>
        {busy ? '正在测试连通性…' : label}
      </button>
      {result && (
        <div className={result.ok ? 'probe-card ok' : 'probe-card err'} role="status">
          <span className="probe-dot" aria-hidden="true" />
          <div className="probe-body">
            <strong>{result.summary}</strong>
            {result.detail && <span>{result.detail}</span>}
          </div>
        </div>
      )}
    </div>
  )
}

export function AsyncButton({ label, action }: { label: string; action: () => Promise<string> }) {
  const [busy, setBusy] = useState(false)
  const [result, setResult] = useState<{ text: string; error: boolean }>()
  async function run() {
    setBusy(true)
    setResult(undefined)
    try {
      setResult({ text: await action(), error: false })
    } catch (error) {
      setResult({ text: String(error), error: true })
    } finally {
      setBusy(false)
    }
  }
  return (
    <div className="test">
      <button type="button" className="secondary-btn" onClick={() => void run()} disabled={busy}>
        {busy ? '运行中…' : label}
      </button>
      {result && <output className={result.error ? 'test-error' : 'test-result'}>{result.text}</output>}
    </div>
  )
}
